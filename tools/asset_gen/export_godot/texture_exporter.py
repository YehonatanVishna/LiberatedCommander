# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib batch TGA->PNG and MappedImage `.data` exporter for Godot.

Reuses `image_codecs.decode_tga_bytes` / `encode_png_rgba` and
`mapped_images.parse_mapped_images` / `mapped_images_to_data_json` with zero
Pillow or external dependencies.
"""

from __future__ import annotations

import hashlib
from pathlib import Path
from typing import Dict, List, Tuple

from tools.asset_gen.export_godot.image_codecs import (
    TgaDecodeError,
    decode_tga_bytes,
    encode_png_rgba,
)
from tools.asset_gen.export_godot.mapped_images import (
    RESERVED_DEVICE_STEMS,
    STEM_RE,
    MappedImageError,
    mapped_images_to_data_json,
    parse_mapped_images,
)

MAX_TGA_FILE_BYTES = 64 * 1024 * 1024
MAX_INI_FILE_BYTES = 16 * 1024 * 1024


class TextureExportError(ValueError):
    """Typed error raised when batch texture or MappedImage export fails."""


def _validate_canonical_stem(raw_stem: str, kind: str) -> str:
    if not isinstance(raw_stem, str) or not raw_stem.isascii():
        raise TextureExportError(f"non-ASCII or invalid {kind} stem {raw_stem!r}")
    stem = raw_stem.lower()
    if not STEM_RE.fullmatch(stem) or stem in RESERVED_DEVICE_STEMS:
        raise TextureExportError(f"non-canonical or reserved {kind} stem {raw_stem!r}")
    return stem


def _read_bounded(path: Path, limit: int, kind: str) -> bytes:
    try:
        if "\x00" in str(path):
            raise TextureExportError(f"{kind} path contains NUL byte")
        with path.open("rb") as fh:
            data = fh.read(limit + 1)
    except TextureExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise TextureExportError(f"failed reading {kind} {path!r}: {exc}") from exc
    if len(data) > limit:
        raise TextureExportError(f"{kind} exceeds {limit} bytes: {path}")
    return data


def _write_bytes(path: Path, data: bytes) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    except (OSError, ValueError, TypeError) as exc:
        raise TextureExportError(f"failed writing {path!r}: {exc}") from exc


def export_tga_directory(
    src_dir: Path,
    dst_dir: Path,
    *,
    max_file_bytes: int = MAX_TGA_FILE_BYTES,
) -> Dict[str, Dict[str, object]]:
    """Decode all ``.tga`` files in ``src_dir`` and write canonical lowercase ``.png`` files."""
    if type(max_file_bytes) is not int or max_file_bytes < 18:
        raise TextureExportError(f"invalid max_file_bytes {max_file_bytes!r}")
    try:
        src = Path(src_dir)
        dst = Path(dst_dir)
        if not src.is_dir():
            raise TextureExportError(f"TGA source directory missing: {src}")
        src_resolved = src.resolve()
        tga_files: List[Path] = []
        for entry in sorted(src.iterdir(), key=lambda p: (p.name.lower(), p.name)):
            if entry.suffix.lower() != ".tga":
                continue
            if entry.is_symlink():
                raise TextureExportError(f"symlink TGA file rejected: {entry}")
            if not entry.is_file():
                continue
            try:
                entry.resolve().relative_to(src_resolved)
            except ValueError as exc:
                raise TextureExportError(f"TGA path escapes source directory: {entry}") from exc
            tga_files.append(entry)
    except TextureExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise TextureExportError(f"failed listing TGA directory {src_dir!r}: {exc}") from exc

    if not tga_files:
        raise TextureExportError(f"no .tga files found in {src}")

    seen_stems: Dict[str, str] = {}
    validated_items: List[Tuple[Path, str]] = []
    for tga_path in tga_files:
        stem = _validate_canonical_stem(tga_path.stem, "texture")
        if stem in seen_stems:
            raise TextureExportError(
                f"case-folded texture collision: {seen_stems[stem]!r} vs {tga_path.name!r}"
            )
        seen_stems[stem] = tga_path.name
        validated_items.append((tga_path, stem))

    # Validate & decode every TGA before writing any PNG to avoid partial outputs.
    encoded_items: List[Tuple[str, str, int, int, bytes]] = []
    for tga_path, stem in validated_items:
        raw = _read_bounded(tga_path, max_file_bytes, "TGA")
        try:
            img = decode_tga_bytes(raw)
            png_bytes = encode_png_rgba(img)
        except (TgaDecodeError, ValueError, TypeError) as exc:
            raise TextureExportError(f"failed decoding TGA {tga_path.name}: {exc}") from exc
        encoded_items.append((f"{stem}.png", tga_path.name, img.width, img.height, png_bytes))

    out_meta: Dict[str, Dict[str, object]] = {}
    for png_name, src_name, width, height, png_bytes in encoded_items:
        _write_bytes(dst / png_name, png_bytes)
        out_meta[png_name] = {
            "height": height,
            "sha256": hashlib.sha256(png_bytes).hexdigest(),
            "source": src_name,
            "width": width,
        }

    return dict(sorted(out_meta.items(), key=lambda kv: kv[0]))


def export_textures_and_mapped_images(
    assets_in: Path,
    assets_out: Path,
    data_out: Path,
) -> Dict[str, object]:
    """Export ``Art/Textures``, ``Art/Terrain``, and ``MappedImages/**/*.ini`` for Godot."""
    try:
        root_in = Path(assets_in)
        root_out = Path(assets_out)
        out_data = Path(data_out)
    except (TypeError, ValueError) as exc:
        raise TextureExportError(f"invalid export path: {exc}") from exc

    textures_meta = export_tga_directory(
        root_in / "Art" / "Textures",
        root_out / "textures",
    )
    terrain_meta = export_tga_directory(
        root_in / "Art" / "Terrain",
        root_out / "terrain",
    )

    mi_root = root_in / "Data" / "INI" / "MappedImages"
    try:
        if not mi_root.is_dir():
            raise TextureExportError(f"MappedImages directory missing: {mi_root}")
        mi_resolved = mi_root.resolve()
        ini_paths: List[Path] = []
        for entry in sorted(
            mi_root.rglob("*"),
            key=lambda p: (p.relative_to(mi_root).as_posix().lower(), p.relative_to(mi_root).as_posix()),
        ):
            if entry.is_symlink():
                raise TextureExportError(f"symlink under MappedImages rejected: {entry}")
            if not entry.is_file() or entry.suffix.lower() != ".ini":
                continue
            try:
                entry.resolve().relative_to(mi_resolved)
            except ValueError as exc:
                raise TextureExportError(f"MappedImage INI escapes source directory: {entry}") from exc
            ini_paths.append(entry)
    except TextureExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise TextureExportError(f"failed listing MappedImages directory {mi_root}: {exc}") from exc

    if not ini_paths:
        raise TextureExportError(f"no MappedImage .ini files found in {mi_root}")

    seen_rel_lower: Dict[str, str] = {}
    tex_dims: Dict[str, Tuple[int, int]] = {
        name: (int(meta["width"]), int(meta["height"]))  # type: ignore[arg-type]
        for name, meta in textures_meta.items()
    }

    merged: List[Dict[str, object]] = []
    seen_names: Dict[str, str] = {}

    for ini_path in ini_paths:
        rel_posix = ini_path.relative_to(mi_root).as_posix()
        rel_lower = rel_posix.lower()
        if rel_lower in seen_rel_lower:
            raise TextureExportError(
                f"case-folded MappedImage INI collision: {seen_rel_lower[rel_lower]!r} vs {rel_posix!r}"
            )
        seen_rel_lower[rel_lower] = rel_posix

        raw = _read_bounded(ini_path, MAX_INI_FILE_BYTES, "MappedImage INI")
        try:
            text = raw.decode("utf-8", errors="strict")
        except UnicodeDecodeError as exc:
            raise TextureExportError(f"non-UTF-8 MappedImage INI {rel_posix}: {exc}") from exc

        try:
            entries = parse_mapped_images(
                text,
                available_textures=tex_dims,
                texture_dir="textures/",
            )
        except MappedImageError as exc:
            raise TextureExportError(f"invalid MappedImage INI {rel_posix}: {exc}") from exc

        for entry in entries:
            name = str(entry["name"])
            name_lower = name.lower()
            if name_lower in seen_names:
                raise TextureExportError(
                    f"duplicate MappedImage name {name!r} in {seen_names[name_lower]!r} and {rel_posix!r}"
                )
            seen_names[name_lower] = rel_posix
            merged.append(entry)

    merged.sort(key=lambda e: str(e["name"]))
    try:
        json_bytes = mapped_images_to_data_json(merged)
    except MappedImageError as exc:
        raise TextureExportError(f"failed serializing mapped_images.data: {exc}") from exc

    _write_bytes(out_data / "mapped_images.data", json_bytes)

    return {
        "mapped_images_count": len(merged),
        "mapped_images_sha256": hashlib.sha256(json_bytes).hexdigest(),
        "terrain": terrain_meta,
        "terrain_count": len(terrain_meta),
        "textures": textures_meta,
        "textures_count": len(textures_meta),
    }
