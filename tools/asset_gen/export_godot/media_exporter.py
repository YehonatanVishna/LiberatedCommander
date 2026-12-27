# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib audio asset copier, `audio_events.data` builder, and font/license exporter.

Validates WAV/MP3/SFNT headers, enforces canonical lowercase ASCII paths and
case-folded collision checks, parses all 6 audio INIs via Phase 0 `ini_reader`,
and cross-checks every internal and on-disk audio reference.
"""

from __future__ import annotations

import hashlib
import json
import math
import re
import struct
from collections.abc import Collection, Mapping
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple, Union

from tools.asset_gen.audio import gen_music
from tools.asset_gen.export_godot.mapped_images import RESERVED_DEVICE_STEMS, STEM_RE
from tools.asset_gen.godot_port import ini_reader
from tools.asset_gen.ini import gen_ini_core

MAX_AUDIO_FILE_BYTES = 32 * 1024 * 1024
MAX_FONT_FILE_BYTES = 16 * 1024 * 1024

_ASCII_INT_RE = re.compile(r"[+-]?[0-9]{1,10}")
_ASCII_FLOAT_RE = re.compile(r"[+-]?[0-9]{1,10}(?:\.[0-9]{1,10})?")

DEFAULT_FONT_SEARCH_DIRS: Tuple[Path, ...] = (
    Path("/usr/share/fonts/truetype/dejavu"),
    Path("/usr/share/fonts/dejavu-sans-fonts"),
    Path("/usr/share/fonts/TTF"),
    Path("/usr/share/fonts/dejavu"),
    Path("C:/Windows/Fonts"),
)

# (source filename, canonical destination filename, required)
FONT_SPECS: Tuple[Tuple[str, str, bool], ...] = (
    ("DejaVuSans.ttf", "dejavu_sans.ttf", True),
    ("DejaVuSans-Bold.ttf", "dejavu_sans_bold.ttf", False),
    ("DejaVuSansMono.ttf", "dejavu_sans_mono.ttf", False),
)

DEJAVU_LICENSE_TEXT = (
    "Fonts are (c) Bitstream (see below). DejaVu changes are in public domain.\n"
    "Glyphs imported from Arev fonts are (c) Tavmjong Bah (see below).\n"
    "\n"
    "Bitstream Vera Fonts Copyright\n"
    "------------------------------\n"
    "Copyright (c) 2003 by Bitstream, Inc. All Rights Reserved. Bitstream Vera is\n"
    "a trademark of Bitstream, Inc.\n"
    "\n"
    "Permission is hereby granted, free of charge, to any person obtaining a copy\n"
    "of the fonts accompanying this license (\"Fonts\") and associated\n"
    "documentation files (the \"Font Software\"), to reproduce and distribute the\n"
    "Font Software, including without limitation the rights to use, copy, merge,\n"
    "publish, distribute, and/or sell copies of the Font Software, and to permit\n"
    "persons to whom the Font Software is furnished to do so, subject to the\n"
    "following conditions:\n"
    "\n"
    "The above copyright and trademark notices and this permission notice shall\n"
    "be included in all copies of one or more of the Font Software typefaces.\n"
    "\n"
    "The Font Software may be modified, altered, or added to, and in particular\n"
    "the designs of glyphs or characters in the Fonts may be modified and\n"
    "additional glyphs or characters may be added to the Fonts, only if the fonts\n"
    "are renamed to names not containing either the words \"Bitstream\" or the\n"
    "word \"Vera\".\n"
    "\n"
    "This License becomes null and void to the extent applicable to Fonts or Font\n"
    "Software that has been modified and is distributed under the \"Bitstream\n"
    "Vera\" names.\n"
    "\n"
    "The Font Software may be sold as part of a larger software package but no\n"
    "copy of one or more of the Font Software typefaces may be sold by itself.\n"
    "\n"
    "THE FONT SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS\n"
    "OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF MERCHANTABILITY,\n"
    "FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF COPYRIGHT, PATENT,\n"
    "TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL BITSTREAM OR THE GNOME\n"
    "FOUNDATION BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, INCLUDING\n"
    "ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL DAMAGES,\n"
    "WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF\n"
    "THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM OTHER DEALINGS IN THE\n"
    "FONT SOFTWARE.\n"
    "\n"
    "Arev Fonts Copyright\n"
    "--------------------\n"
    "Copyright (c) 2006 by Tavmjong Bah. All Rights Reserved.\n"
    "\n"
    "Permission is hereby granted, free of charge, to any person obtaining a copy\n"
    "of the font accompanying this license (\"Font\") and associated documentation\n"
    "files (the \"Font Software\"), to reproduce and distribute the modifications,\n"
    "including without limitation the rights to use, copy, merge, publish,\n"
    "distribute, and/or sell copies of the Font Software, and to permit persons\n"
    "to whom the Font Software is furnished to do so, subject to the following\n"
    "conditions:\n"
    "\n"
    "The above copyright and trademark notices and this permission notice shall\n"
    "be included in all copies of one or more of the Font Software typefaces.\n"
    "\n"
    "The Font Software may be modified, altered, or added to, and in particular\n"
    "the designs of glyphs or characters in the Fonts may be modified and\n"
    "additional glyphs or characters may be added to the Fonts, only if the fonts\n"
    "are renamed to names not containing either the words \"Arev\" or the word\n"
    "\"Bitstream\" or the word \"Vera\".\n"
    "\n"
    "This License becomes null and void to the extent applicable to Fonts or Font\n"
    "Software that has been modified and is distributed under the \"Arev\" names.\n"
    "\n"
    "THE FONT SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS\n"
    "OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF MERCHANTABILITY,\n"
    "FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF COPYRIGHT, PATENT,\n"
    "TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL TAVMJONG BAH BE LIABLE FOR\n"
    "ANY CLAIM, DAMAGES OR OTHER LIABILITY, INCLUDING ANY GENERAL, SPECIAL,\n"
    "INDIRECT, INCIDENTAL, OR CONSEQUENTIAL DAMAGES, WHETHER IN AN ACTION OF\n"
    "CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE\n"
    "FONT SOFTWARE OR THE USE OR OTHER DEALINGS IN THE FONT SOFTWARE.\n"
)


class MediaExportError(ValueError):
    """Typed error raised when audio, audio_events.data, font, or license export fails."""


def _validate_canonical_stem(raw_stem: str, kind: str) -> str:
    if not isinstance(raw_stem, str) or not raw_stem.isascii():
        raise MediaExportError(f"non-ASCII or invalid {kind} stem {raw_stem!r}")
    stem = raw_stem.lower()
    if not STEM_RE.fullmatch(stem) or stem in RESERVED_DEVICE_STEMS:
        raise MediaExportError(f"non-canonical or reserved {kind} stem {raw_stem!r}")
    return stem


def _read_bounded(path: Union[Path, str], limit: int, kind: str) -> bytes:
    try:
        if isinstance(path, str) and "\x00" in path:
            raise MediaExportError(f"{kind} path contains NUL byte")
        p = Path(path)
        if "\x00" in str(p):
            raise MediaExportError(f"{kind} path contains NUL byte")
        with p.open("rb") as fh:
            data = fh.read(limit + 1)
    except MediaExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise MediaExportError(f"failed reading {kind} {path!r}: {exc}") from exc
    if len(data) > limit:
        raise MediaExportError(f"{kind} exceeds {limit} bytes: {path!r}")
    return data


def _write_bytes(path: Path, data: bytes) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    except (OSError, ValueError, TypeError) as exc:
        raise MediaExportError(f"failed writing {path!r}: {exc}") from exc


def _dump_json(obj: object) -> bytes:
    try:
        return json.dumps(
            obj,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError) as exc:
        raise MediaExportError(f"failed serializing audio_events.data: {exc}") from exc


# ---------------------------------------------------------------------------
# Binary format validators (WAV, MP3, SFNT TTF/OTF)
# ---------------------------------------------------------------------------

def validate_wav_bytes(raw: bytes) -> Dict[str, int]:
    """Validate a RIFF WAVE PCM byte stream and return format metadata."""
    if not isinstance(raw, (bytes, bytearray)):
        raise MediaExportError("expected bytes for WAV input")
    n = len(raw)
    if n < 44 or n > MAX_AUDIO_FILE_BYTES:
        raise MediaExportError(f"WAV size {n} out of allowed bounds")
    buf = raw if isinstance(raw, bytes) else bytes(raw)
    if buf[:4] != b"RIFF" or buf[8:12] != b"WAVE":
        raise MediaExportError("not a valid RIFF WAVE file")
    try:
        (riff_size,) = struct.unpack_from("<I", buf, 4)
        if riff_size < 36 or 8 + riff_size != n:
            raise MediaExportError(f"invalid WAV RIFF size {riff_size} for {n} bytes")
        end = 8 + riff_size
        pos = 12
        seen_fmt = False
        seen_data = False
        channels = 0
        sample_rate = 0
        bits_per_sample = 0
        block_align = 0
        data_size = 0

        while pos < end:
            if pos + 8 > end:
                raise MediaExportError("truncated WAV chunk header")
            tag = buf[pos : pos + 4]
            (size,) = struct.unpack_from("<I", buf, pos + 4)
            chunk_start = pos + 8
            chunk_end = chunk_start + size
            next_pos = chunk_end + (size & 1)
            if chunk_end > end or next_pos > end:
                raise MediaExportError(f"WAV chunk {tag!r} extends past container")
            payload = buf[chunk_start:chunk_end]
            pos = next_pos

            if tag == b"fmt ":
                if seen_fmt:
                    raise MediaExportError("duplicate WAV fmt chunk")
                if len(payload) < 16:
                    raise MediaExportError("WAV fmt chunk shorter than 16 bytes")
                audio_fmt, channels, sample_rate, byte_rate, block_align, bits_per_sample = (
                    struct.unpack_from("<HHIIHH", payload, 0)
                )
                if audio_fmt != 1:
                    raise MediaExportError(f"unsupported WAV format tag {audio_fmt} (expected PCM=1)")
                if channels not in (1, 2):
                    raise MediaExportError(f"unsupported WAV channel count {channels}")
                if sample_rate <= 0:
                    raise MediaExportError(f"invalid WAV sample rate {sample_rate}")
                if bits_per_sample not in (8, 16, 24, 32):
                    raise MediaExportError(f"unsupported WAV bit depth {bits_per_sample}")
                expected_align = channels * (bits_per_sample // 8)
                if block_align != expected_align:
                    raise MediaExportError(
                        f"WAV block_align {block_align} != expected {expected_align}"
                    )
                if byte_rate != sample_rate * expected_align:
                    raise MediaExportError(
                        f"WAV byte_rate {byte_rate} != expected {sample_rate * expected_align}"
                    )
                seen_fmt = True
            elif tag == b"data":
                if seen_data:
                    raise MediaExportError("duplicate WAV data chunk")
                data_size = size
                seen_data = True

        if not seen_fmt or not seen_data:
            raise MediaExportError("WAV missing required fmt or data chunk")
        if data_size == 0 or (data_size % block_align) != 0:
            raise MediaExportError(
                f"WAV data size {data_size} is empty or not aligned to {block_align}"
            )
        return {
            "bits_per_sample": bits_per_sample,
            "channels": channels,
            "data_size": data_size,
            "sample_rate": sample_rate,
        }
    except MediaExportError:
        raise
    except (struct.error, IndexError, OverflowError, ValueError) as exc:
        raise MediaExportError(f"malformed WAV data: {exc}") from exc


def _validate_mpeg_frame_header(buf: bytes, offset: int) -> None:
    if offset + 4 > len(buf):
        raise MediaExportError("truncated MPEG audio frame header")
    b0, b1, b2 = buf[offset], buf[offset + 1], buf[offset + 2]
    if b0 != 0xFF or (b1 & 0xE0) != 0xE0:
        raise MediaExportError("MP3 missing valid MPEG frame sync")
    version_bits = (b1 >> 3) & 0x03
    layer_bits = (b1 >> 1) & 0x03
    bitrate_idx = (b2 >> 4) & 0x0F
    srate_idx = (b2 >> 2) & 0x03
    if version_bits == 0x01:
        raise MediaExportError("MP3 uses reserved MPEG version")
    if layer_bits == 0x00:
        raise MediaExportError("MP3 uses reserved MPEG layer")
    if bitrate_idx == 0x0F:
        raise MediaExportError("MP3 uses invalid bitrate index")
    if srate_idx == 0x03:
        raise MediaExportError("MP3 uses reserved sample-rate index")


def validate_mp3_bytes(raw: bytes) -> None:
    """Validate that ``raw`` starts with a bounded ID3v2 tag + valid MPEG frame header."""
    if not isinstance(raw, (bytes, bytearray)):
        raise MediaExportError("expected bytes for MP3 input")
    n = len(raw)
    if n < 4 or n > MAX_AUDIO_FILE_BYTES:
        raise MediaExportError(f"MP3 size {n} out of allowed bounds")
    buf = raw if isinstance(raw, bytes) else bytes(raw)
    if buf[:3] == b"ID3":
        if n < 10:
            raise MediaExportError("truncated ID3v2 header")
        ver_major, ver_minor, flags = buf[3], buf[4], buf[5]
        if ver_major == 0xFF or ver_minor == 0xFF:
            raise MediaExportError("invalid ID3v2 version bytes")
        size_bytes = buf[6:10]
        if any((b & 0x80) != 0 for b in size_bytes):
            raise MediaExportError("invalid ID3v2 syncsafe size")
        tag_size = (
            (size_bytes[0] << 21)
            | (size_bytes[1] << 14)
            | (size_bytes[2] << 7)
            | size_bytes[3]
        )
        has_footer = ver_major == 4 and bool(flags & 0x10)
        audio_start = 10 + tag_size + (10 if has_footer else 0)
        if audio_start + 4 > n:
            raise MediaExportError("ID3v2 tag extends past MP3 file length")
        _validate_mpeg_frame_header(buf, audio_start)
        return
    _validate_mpeg_frame_header(buf, 0)


def validate_ttf_bytes(raw: bytes) -> None:
    """Validate SFNT header magic, table directory bounds, and every table record."""
    if not isinstance(raw, (bytes, bytearray)):
        raise MediaExportError("expected bytes for font input")
    n = len(raw)
    if n < 12 or n > MAX_FONT_FILE_BYTES:
        raise MediaExportError(f"font size {n} out of allowed bounds")
    buf = raw if isinstance(raw, bytes) else bytes(raw)
    magic = buf[:4]
    if magic not in (b"\x00\x01\x00\x00", b"OTTO", b"true"):
        raise MediaExportError(f"unsupported SFNT font magic {magic!r}")
    (num_tables,) = struct.unpack_from(">H", buf, 4)
    table_dir_end = 12 + num_tables * 16
    if num_tables < 1 or table_dir_end > n:
        raise MediaExportError(
            f"invalid SFNT table count {num_tables} for {n}-byte font"
        )
    for idx in range(num_tables):
        rec_off = 12 + idx * 16
        tag, _checksum, tbl_offset, tbl_length = struct.unpack_from(">4sIII", buf, rec_off)
        if tbl_offset < table_dir_end or tbl_offset + tbl_length > n:
            raise MediaExportError(
                f"SFNT table {tag!r} range [{tbl_offset}, {tbl_offset + tbl_length}) out of bounds for {n} bytes"
            )


# ---------------------------------------------------------------------------
# Audio binary copier
# ---------------------------------------------------------------------------

def _list_audio_dir(directory: Path, ext: str) -> List[Path]:
    try:
        if not directory.is_dir():
            raise MediaExportError(f"audio source directory missing: {directory}")
        dir_resolved = directory.resolve()
        files: List[Path] = []
        for entry in sorted(directory.iterdir(), key=lambda p: (p.name.lower(), p.name)):
            if entry.suffix.lower() != ext:
                continue
            if entry.is_symlink():
                raise MediaExportError(f"symlink audio file rejected: {entry}")
            if not entry.is_file():
                continue
            try:
                entry.resolve().relative_to(dir_resolved)
            except ValueError as exc:
                raise MediaExportError(f"audio path escapes source directory: {entry}") from exc
            files.append(entry)
    except MediaExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise MediaExportError(f"failed listing audio directory {directory}: {exc}") from exc
    if not files:
        raise MediaExportError(f"no {ext} files found in {directory}")
    return files


def export_audio_assets(assets_in: Path, assets_out: Path) -> Dict[str, object]:
    """Validate and copy WAV/MP3 audio files verbatim into Godot ``audio/`` buckets."""
    try:
        root_in = Path(assets_in)
        root_out = Path(assets_out)
    except (TypeError, ValueError) as exc:
        raise MediaExportError(f"invalid audio export path: {exc}") from exc

    sounds_files = _list_audio_dir(root_in / "Data" / "Audio" / "Sounds", ".wav")
    speech_files = _list_audio_dir(root_in / "Data" / "Audio" / "Speech" / "English", ".wav")
    music_files = _list_audio_dir(root_in / "Data" / "Audio" / "Tracks", ".mp3")

    seen_dests: Dict[str, str] = {}
    plan: List[Tuple[Path, str, str, str]] = []

    def _plan_one(src_path: Path, bucket: str, ext: str) -> None:
        stem = _validate_canonical_stem(src_path.stem, f"audio ({bucket})")
        rel_out = f"audio/{bucket}/{stem}{ext}"
        if rel_out in seen_dests:
            raise MediaExportError(
                f"case-folded audio collision for {rel_out!r}: {seen_dests[rel_out]!r} vs {src_path.name!r}"
            )
        seen_dests[rel_out] = src_path.name
        plan.append((src_path, bucket, ext, rel_out))

    for src_path in sounds_files:
        bucket = "voices" if src_path.stem.lower().startswith("vo_") else "sfx"
        _plan_one(src_path, bucket, ".wav")
    for src_path in speech_files:
        _plan_one(src_path, "speech", ".wav")
    for src_path in music_files:
        _plan_one(src_path, "music", ".mp3")

    # Validate every audio file before writing any destination file (no partial outputs).
    for src_path, bucket, ext, _rel_out in plan:
        raw = _read_bounded(src_path, MAX_AUDIO_FILE_BYTES, f"audio ({bucket})")
        if ext == ".wav":
            validate_wav_bytes(raw)
        else:
            validate_mp3_bytes(raw)

    exported_files: Dict[str, Dict[str, object]] = {}
    counts = {"music": 0, "sfx": 0, "speech": 0, "voices": 0}
    for src_path, bucket, ext, rel_out in plan:
        raw = _read_bounded(src_path, MAX_AUDIO_FILE_BYTES, f"audio ({bucket})")
        if ext == ".wav":
            validate_wav_bytes(raw)
        else:
            validate_mp3_bytes(raw)
        _write_bytes(root_out / rel_out, raw)
        exported_files[rel_out] = {
            "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest(),
            "source": src_path.name,
        }
        counts[bucket] += 1

    return {
        "counts": counts,
        "files": dict(sorted(exported_files.items(), key=lambda kv: kv[0])),
        "total_files": len(exported_files),
    }


# ---------------------------------------------------------------------------
# Audio INI -> audio_events.data
# ---------------------------------------------------------------------------

def _field_values(blk: ini_reader.IniBlock, name: str) -> Optional[List[str]]:
    target = name.lower()
    matches = [k for k in blk.fields if k.lower() == target]
    if len(matches) > 1:
        raise MediaExportError(
            f"ambiguous case-variant duplicate field {name!r} in {blk.type} {blk.name!r}: {matches}"
        )
    if not matches:
        return None
    return blk.fields[matches[0]]


def _field_last(blk: ini_reader.IniBlock, name: str) -> Optional[str]:
    vals = _field_values(blk, name)
    return vals[-1] if vals else None


def _parse_int(raw: Optional[str], field_name: str, ctx: str, *, allow_percent: bool = False) -> int:
    if raw is None:
        raise MediaExportError(f"{ctx}: missing integer field {field_name}")
    s = raw.strip()
    if allow_percent and s.endswith("%"):
        s = s[:-1].strip()
    if not _ASCII_INT_RE.fullmatch(s):
        raise MediaExportError(f"{ctx}: invalid integer {raw!r} for {field_name}")
    return int(s)


def _parse_float(raw: Optional[str], field_name: str, ctx: str) -> float:
    if raw is None:
        raise MediaExportError(f"{ctx}: missing numeric field {field_name}")
    s = raw.strip()
    if not _ASCII_FLOAT_RE.fullmatch(s):
        raise MediaExportError(f"{ctx}: invalid numeric {raw!r} for {field_name}")
    val = float(s)
    if not math.isfinite(val):
        raise MediaExportError(f"{ctx}: non-finite numeric {raw!r} for {field_name}")
    return val


def _parse_bool(raw: Optional[str], field_name: str, ctx: str) -> bool:
    if raw is None:
        raise MediaExportError(f"{ctx}: missing bool field {field_name}")
    s = raw.strip().lower()
    if s in ("yes", "true", "1"):
        return True
    if s in ("no", "false", "0"):
        return False
    raise MediaExportError(f"{ctx}: invalid bool {raw!r} for {field_name}")


def _parse_ini_safe(text: str, label: str) -> List[ini_reader.IniBlock]:
    if not isinstance(text, str):
        raise MediaExportError(f"{label}: expected INI text str")
    try:
        return ini_reader.parse_ini(text)
    except ini_reader.IniParseError as exc:
        raise MediaExportError(f"{label}: INI parse error: {exc}") from exc


def _resolve_audio_filename(raw_name: str, ext: str, ctx: str) -> Tuple[str, str]:
    cleaned = raw_name.strip().replace("\\", "/")
    if not cleaned or "/" in cleaned or ".." in cleaned:
        raise MediaExportError(f"{ctx}: invalid audio filename {raw_name!r}")
    if cleaned.lower().endswith(ext):
        base = cleaned[: -len(ext)]
    else:
        base = cleaned
    stem = _validate_canonical_stem(base, ctx)
    return stem, f"{stem}{ext}"


def build_audio_events_data(
    ini_files: Optional[Mapping[str, str]] = None,
    available_audio_files: Optional[Collection[str]] = None,
) -> Dict[str, object]:
    """Build canonical ``audio_events.data`` dict from the 6 audio INI files."""
    using_defaults = ini_files is None
    if using_defaults:
        src_map: Mapping[str, str] = gen_ini_core.get_core_ini_files()
    else:
        if not isinstance(ini_files, Mapping):
            raise MediaExportError("ini_files must be a mapping of path -> INI text")
        src_map = ini_files

    required_keys = (
        "Data/INI/AudioSettings.ini",
        "Data/INI/Default/SoundEffects.ini",
        "Data/INI/SoundEffects.ini",
        "Data/INI/Default/Speech.ini",
        "Data/INI/Speech.ini",
        "Data/INI/Eva.ini",
        "Data/INI/Default/Music.ini",
        "Data/INI/Music.ini",
        "Data/INI/MiscAudio.ini",
    )
    for key in required_keys:
        if key not in src_map:
            raise MediaExportError(f"missing required audio INI entry {key!r}")

    avail_set: Optional[frozenset[str]] = None
    if available_audio_files is not None:
        if (
            not isinstance(available_audio_files, Collection)
            or isinstance(available_audio_files, (str, bytes, bytearray, Mapping))
        ):
            raise MediaExportError(
                "available_audio_files must be a set/list/tuple of relative audio paths"
            )
        if not all(isinstance(item, str) for item in available_audio_files):
            raise MediaExportError("available_audio_files elements must be strings")
        avail_set = frozenset(available_audio_files)

    # 1. AudioSettings.ini
    as_blocks = [b for b in _parse_ini_safe(src_map["Data/INI/AudioSettings.ini"], "AudioSettings.ini") if b.type.lower() == "audiosettings"]
    if len(as_blocks) != 1:
        raise MediaExportError(f"expected exactly 1 AudioSettings block, got {len(as_blocks)}")
    ab = as_blocks[0]
    sounds_ext_raw = _field_last(ab, "SoundsExtension")
    if sounds_ext_raw is None or not sounds_ext_raw.strip():
        raise MediaExportError("AudioSettings: missing SoundsExtension")
    settings = {
        "audio_footprint_bytes": _parse_int(_field_last(ab, "AudioFootprintInBytes"), "AudioFootprintInBytes", "AudioSettings"),
        "default_2d_speaker_type": _parse_int(_field_last(ab, "Default2DSpeakerType"), "Default2DSpeakerType", "AudioSettings"),
        "default_3d_sound_volume": _parse_int(_field_last(ab, "Default3DSoundVolume"), "Default3DSoundVolume", "AudioSettings"),
        "default_3d_speaker_type": _parse_int(_field_last(ab, "Default3DSpeakerType"), "Default3DSpeakerType", "AudioSettings"),
        "default_money_transaction_volume": _parse_int(_field_last(ab, "DefaultMoneyTransactionVolume"), "DefaultMoneyTransactionVolume", "AudioSettings"),
        "default_music_volume": _parse_int(_field_last(ab, "DefaultMusicVolume"), "DefaultMusicVolume", "AudioSettings"),
        "default_sound_volume": _parse_int(_field_last(ab, "DefaultSoundVolume"), "DefaultSoundVolume", "AudioSettings"),
        "default_speech_volume": _parse_int(_field_last(ab, "DefaultSpeechVolume"), "DefaultSpeechVolume", "AudioSettings"),
        "global_max_range": _parse_int(_field_last(ab, "GlobalMaxRange"), "GlobalMaxRange", "AudioSettings"),
        "global_min_range": _parse_int(_field_last(ab, "GlobalMinRange"), "GlobalMinRange", "AudioSettings"),
        "microphone_height_above_terrain": _parse_float(_field_last(ab, "MicrophoneDesiredHeightAboveTerrain"), "MicrophoneDesiredHeightAboveTerrain", "AudioSettings"),
        "microphone_max_percent_between_ground_and_camera": _parse_int(_field_last(ab, "MicrophoneMaxPercentageBetweenGroundAndCamera"), "MicrophoneMaxPercentageBetweenGroundAndCamera", "AudioSettings", allow_percent=True),
        "min_sample_volume": _parse_int(_field_last(ab, "MinSampleVolume"), "MinSampleVolume", "AudioSettings"),
        "output_bits": _parse_int(_field_last(ab, "OutputBits"), "OutputBits", "AudioSettings"),
        "output_channels": _parse_int(_field_last(ab, "OutputChannels"), "OutputChannels", "AudioSettings"),
        "output_rate": _parse_int(_field_last(ab, "OutputRate"), "OutputRate", "AudioSettings"),
        "relative_2d_volume": _parse_int(_field_last(ab, "Relative2DVolume"), "Relative2DVolume", "AudioSettings"),
        "sample_count_2d": _parse_int(_field_last(ab, "SampleCount2D"), "SampleCount2D", "AudioSettings"),
        "sample_count_3d": _parse_int(_field_last(ab, "SampleCount3D"), "SampleCount3D", "AudioSettings"),
        "sounds_extension": sounds_ext_raw.strip().lower(),
        "stream_count": _parse_int(_field_last(ab, "StreamCount"), "StreamCount", "AudioSettings"),
        "time_between_drawable_sounds_ms": _parse_int(_field_last(ab, "TimeBetweenDrawableSounds"), "TimeBetweenDrawableSounds", "AudioSettings"),
        "time_to_fade_audio_ms": _parse_int(_field_last(ab, "TimeToFadeAudio"), "TimeToFadeAudio", "AudioSettings"),
        "use_digital": _parse_bool(_field_last(ab, "UseDigital"), "UseDigital", "AudioSettings"),
        "use_midi": _parse_bool(_field_last(ab, "UseMidi"), "UseMidi", "AudioSettings"),
        "zoom_max_distance": _parse_float(_field_last(ab, "ZoomMaxDistance"), "ZoomMaxDistance", "AudioSettings"),
        "zoom_min_distance": _parse_float(_field_last(ab, "ZoomMinDistance"), "ZoomMinDistance", "AudioSettings"),
        "zoom_sound_volume_percent": _parse_int(_field_last(ab, "ZoomSoundVolumePercentageAmount"), "ZoomSoundVolumePercentageAmount", "AudioSettings", allow_percent=True),
    }
    for pos_key in (
        "output_rate",
        "output_bits",
        "output_channels",
        "audio_footprint_bytes",
        "sample_count_2d",
        "sample_count_3d",
        "stream_count",
    ):
        if settings[pos_key] <= 0:  # type: ignore[operator]
            raise MediaExportError(f"AudioSettings: {pos_key} must be positive, got {settings[pos_key]!r}")
    for nn_key in (
        "min_sample_volume",
        "default_sound_volume",
        "default_3d_sound_volume",
        "default_speech_volume",
        "default_music_volume",
        "default_money_transaction_volume",
        "relative_2d_volume",
        "global_min_range",
        "global_max_range",
        "time_between_drawable_sounds_ms",
        "time_to_fade_audio_ms",
        "microphone_height_above_terrain",
        "microphone_max_percent_between_ground_and_camera",
        "zoom_min_distance",
        "zoom_max_distance",
        "zoom_sound_volume_percent",
    ):
        if settings[nn_key] < 0:  # type: ignore[operator]
            raise MediaExportError(f"AudioSettings: {nn_key} must be non-negative, got {settings[nn_key]!r}")
    if settings["global_min_range"] > settings["global_max_range"]:  # type: ignore[operator]
        raise MediaExportError("AudioSettings: GlobalMinRange exceeds GlobalMaxRange")
    if settings["zoom_min_distance"] > settings["zoom_max_distance"]:  # type: ignore[operator]
        raise MediaExportError("AudioSettings: ZoomMinDistance exceeds ZoomMaxDistance")

    # 2. SoundEffects.ini (with defaults)
    def_sfx_blocks = [b for b in _parse_ini_safe(src_map["Data/INI/Default/SoundEffects.ini"], "Default/SoundEffects.ini") if b.type.lower() == "audioevent"]
    if len(def_sfx_blocks) > 1:
        raise MediaExportError(f"Default/SoundEffects.ini: expected at most 1 AudioEvent block, got {len(def_sfx_blocks)}")
    def_sfx = def_sfx_blocks[0] if def_sfx_blocks else None
    def_volume = _parse_int(_field_last(def_sfx, "Volume"), "Volume", "DefaultSoundEffect") if (def_sfx and _field_last(def_sfx, "Volume") is not None) else 80
    def_min_volume = _parse_int(_field_last(def_sfx, "MinVolume"), "MinVolume", "DefaultSoundEffect") if (def_sfx and _field_last(def_sfx, "MinVolume") is not None) else 0
    def_limit = _parse_int(_field_last(def_sfx, "Limit"), "Limit", "DefaultSoundEffect") if (def_sfx and _field_last(def_sfx, "Limit") is not None) else 4
    def_priority = (_field_last(def_sfx, "Priority") if def_sfx else None) or "NORMAL"
    def_types = ((_field_last(def_sfx, "Type") if def_sfx else None) or "WORLD").split()
    def_min_range = _parse_int(_field_last(def_sfx, "MinRange"), "MinRange", "DefaultSoundEffect") if (def_sfx and _field_last(def_sfx, "MinRange") is not None) else settings["global_min_range"]
    def_max_range = _parse_int(_field_last(def_sfx, "MaxRange"), "MaxRange", "DefaultSoundEffect") if (def_sfx and _field_last(def_sfx, "MaxRange") is not None) else settings["global_max_range"]
    if def_volume < 0 or def_min_volume < 0 or def_limit < 0 or def_min_range < 0 or def_max_range < def_min_range:
        raise MediaExportError("DefaultSoundEffect: negative or inverted numeric bounds")

    sound_effects: Dict[str, Dict[str, object]] = {}
    seen_sfx_lower: Dict[str, str] = {}
    for blk in _parse_ini_safe(src_map["Data/INI/SoundEffects.ini"], "SoundEffects.ini"):
        if blk.type.lower() != "audioevent":
            continue
        ev_name = blk.name.strip()
        if not ev_name:
            raise MediaExportError("SoundEffects.ini: empty AudioEvent name")
        ev_lower = ev_name.lower()
        if ev_lower in seen_sfx_lower:
            raise MediaExportError(
                f"SoundEffects.ini: duplicate AudioEvent {ev_name!r} (conflicts with {seen_sfx_lower[ev_lower]!r})"
            )
        seen_sfx_lower[ev_lower] = ev_name
        all_sounds = _field_values(blk, "Sounds") or []
        if any(not s.strip() for s in all_sounds):
            raise MediaExportError(f"SoundEffects.ini: AudioEvent {ev_name!r} has empty Sounds line")
        raw_sounds = all_sounds[-1] if all_sounds else None
        sound_tokens = raw_sounds.split() if raw_sounds else []
        if not sound_tokens:
            raise MediaExportError(f"SoundEffects.ini: AudioEvent {ev_name!r} has no Sounds")

        resolved_stems: List[str] = []
        resolved_files: List[str] = []
        for tok in sound_tokens:
            stem, fname = _resolve_audio_filename(tok, ".wav", f"AudioEvent {ev_name}")
            bucket = "voices" if stem.startswith("vo_") else "sfx"
            resolved_stems.append(stem)
            resolved_files.append(f"audio/{bucket}/{fname}")

        vol_raw = _field_last(blk, "Volume")
        min_vol_raw = _field_last(blk, "MinVolume")
        lim_raw = _field_last(blk, "Limit")
        prio_raw = _field_last(blk, "Priority")
        type_raw = _field_last(blk, "Type")
        min_r_raw = _field_last(blk, "MinRange")
        max_r_raw = _field_last(blk, "MaxRange")
        ctrl_raw = _field_last(blk, "Control")
        loop = "loop" in (ctrl_raw.lower().split() if ctrl_raw else [])

        volume = _parse_int(vol_raw, "Volume", f"AudioEvent {ev_name}") if vol_raw is not None else def_volume
        min_volume = _parse_int(min_vol_raw, "MinVolume", f"AudioEvent {ev_name}") if min_vol_raw is not None else def_min_volume
        limit = _parse_int(lim_raw, "Limit", f"AudioEvent {ev_name}") if lim_raw is not None else def_limit
        min_range = _parse_int(min_r_raw, "MinRange", f"AudioEvent {ev_name}") if min_r_raw is not None else def_min_range
        max_range = _parse_int(max_r_raw, "MaxRange", f"AudioEvent {ev_name}") if max_r_raw is not None else def_max_range
        if volume < 0 or min_volume < 0 or limit < 0 or min_range < 0 or max_range < min_range:
            raise MediaExportError(
                f"SoundEffects.ini: AudioEvent {ev_name!r} has negative or inverted numeric bounds"
            )

        sound_effects[ev_name] = {
            "files": resolved_files,
            "limit": limit,
            "loop": loop,
            "max_range": max_range,
            "min_range": min_range,
            "min_volume": min_volume,
            "priority": (prio_raw or def_priority).strip().upper(),
            "sounds": resolved_stems,
            "types": [t.upper() for t in (type_raw.split() if type_raw else def_types)],
            "volume": volume,
        }

    # 3. Speech.ini (with defaults)
    def_sp_blocks = [b for b in _parse_ini_safe(src_map["Data/INI/Default/Speech.ini"], "Default/Speech.ini") if b.type.lower() == "dialogevent"]
    if len(def_sp_blocks) > 1:
        raise MediaExportError(f"Default/Speech.ini: expected at most 1 DialogEvent block, got {len(def_sp_blocks)}")
    def_sp = def_sp_blocks[0] if def_sp_blocks else None
    def_sp_vol = _parse_int(_field_last(def_sp, "Volume"), "Volume", "DefaultDialog") if (def_sp and _field_last(def_sp, "Volume") is not None) else 90
    if def_sp_vol < 0:
        raise MediaExportError(f"DefaultDialog: negative Volume {def_sp_vol}")
    def_sp_types = ((_field_last(def_sp, "Type") if def_sp else None) or "VOICE PLAYER").split()

    speech: Dict[str, Dict[str, object]] = {}
    seen_sp_lower: Dict[str, str] = {}
    for blk in _parse_ini_safe(src_map["Data/INI/Speech.ini"], "Speech.ini"):
        if blk.type.lower() != "dialogevent":
            continue
        ev_name = blk.name.strip()
        if not ev_name:
            raise MediaExportError("Speech.ini: empty DialogEvent name")
        ev_lower = ev_name.lower()
        if ev_lower in seen_sp_lower:
            raise MediaExportError(
                f"Speech.ini: duplicate DialogEvent {ev_name!r} (conflicts with {seen_sp_lower[ev_lower]!r})"
            )
        seen_sp_lower[ev_lower] = ev_name
        raw_fn = _field_last(blk, "Filename")
        if raw_fn is None:
            raise MediaExportError(f"Speech.ini: DialogEvent {ev_name!r} missing Filename")
        _stem, fname = _resolve_audio_filename(raw_fn, ".wav", f"DialogEvent {ev_name}")
        vol_raw = _field_last(blk, "Volume")
        volume = _parse_int(vol_raw, "Volume", f"DialogEvent {ev_name}") if vol_raw is not None else def_sp_vol
        if volume < 0:
            raise MediaExportError(f"Speech.ini: DialogEvent {ev_name!r} negative Volume {volume}")
        type_raw = _field_last(blk, "Type")
        speech[ev_name] = {
            "file": f"audio/speech/{fname}",
            "filename": fname,
            "types": [t.upper() for t in (type_raw.split() if type_raw else def_sp_types)],
            "volume": volume,
        }

    # 4. Eva.ini (cross-checked against Speech.ini)
    eva: Dict[str, Dict[str, object]] = {}
    seen_eva_lower: Dict[str, str] = {}
    for blk in _parse_ini_safe(src_map["Data/INI/Eva.ini"], "Eva.ini"):
        if blk.type.lower() != "evaevent":
            continue
        ev_name = blk.name.strip()
        if not ev_name:
            raise MediaExportError("Eva.ini: empty EvaEvent name")
        ev_lower = ev_name.lower()
        if ev_lower in seen_eva_lower:
            raise MediaExportError(
                f"Eva.ini: duplicate EvaEvent {ev_name!r} (conflicts with {seen_eva_lower[ev_lower]!r})"
            )
        seen_eva_lower[ev_lower] = ev_name
        side_sounds: Dict[str, List[str]] = {}
        seen_sides_lower: Dict[str, str] = {}
        for child in blk.children:
            if child.type.lower() != "sidesounds":
                continue
            side = (_field_last(child, "Side") or "").strip()
            if not side:
                raise MediaExportError(f"EvaEvent {ev_name!r}: SideSounds missing Side")
            side_lower = side.lower()
            if side_lower in seen_sides_lower:
                raise MediaExportError(
                    f"EvaEvent {ev_name!r}: duplicate SideSounds {side!r} (conflicts with {seen_sides_lower[side_lower]!r})"
                )
            seen_sides_lower[side_lower] = side
            sounds_raw = _field_last(child, "Sounds")
            tokens = sounds_raw.split() if sounds_raw else []
            if not tokens:
                raise MediaExportError(f"EvaEvent {ev_name!r}: SideSounds {side!r} empty Sounds")
            for tok in tokens:
                if tok not in speech:
                    raise MediaExportError(
                        f"EvaEvent {ev_name!r} side {side!r} references missing DialogEvent {tok!r}"
                    )
            side_sounds[side] = tokens
        if not side_sounds:
            raise MediaExportError(f"EvaEvent {ev_name!r}: missing SideSounds children")
        exp_ms = _parse_int(_field_last(blk, "ExpirationTimeMS"), "ExpirationTimeMS", f"EvaEvent {ev_name}")
        prio = _parse_int(_field_last(blk, "Priority"), "Priority", f"EvaEvent {ev_name}")
        between_ms = _parse_int(_field_last(blk, "TimeBetweenChecksMS"), "TimeBetweenChecksMS", f"EvaEvent {ev_name}")
        if exp_ms < 0 or prio < 0 or between_ms < 0:
            raise MediaExportError(f"EvaEvent {ev_name!r}: negative priority/timing value")
        eva[ev_name] = {
            "expiration_time_ms": exp_ms,
            "priority": prio,
            "side_sounds": dict(sorted(side_sounds.items(), key=lambda kv: kv[0])),
            "time_between_checks_ms": between_ms,
        }

    # 5. Music.ini (with defaults + kind lookup from gen_music.TRACKS)
    track_kinds: Dict[str, str] = {
        fname.lower(): kind for fname, kind, _fn in gen_music.TRACKS
    }
    def_mus_blocks = [b for b in _parse_ini_safe(src_map["Data/INI/Default/Music.ini"], "Default/Music.ini") if b.type.lower() == "musictrack"]
    if len(def_mus_blocks) > 1:
        raise MediaExportError(f"Default/Music.ini: expected at most 1 MusicTrack block, got {len(def_mus_blocks)}")
    def_mus = def_mus_blocks[0] if def_mus_blocks else None
    def_mus_vol = _parse_int(_field_last(def_mus, "Volume"), "Volume", "DefaultMusicTrack") if (def_mus and _field_last(def_mus, "Volume") is not None) else 60
    if def_mus_vol < 0:
        raise MediaExportError(f"DefaultMusicTrack: negative Volume {def_mus_vol}")

    music: Dict[str, Dict[str, object]] = {}
    seen_mus_lower: Dict[str, str] = {}
    for blk in _parse_ini_safe(src_map["Data/INI/Music.ini"], "Music.ini"):
        if blk.type.lower() != "musictrack":
            continue
        ev_name = blk.name.strip()
        if not ev_name:
            raise MediaExportError("Music.ini: empty MusicTrack name")
        ev_lower = ev_name.lower()
        if ev_lower in seen_mus_lower:
            raise MediaExportError(
                f"Music.ini: duplicate MusicTrack {ev_name!r} (conflicts with {seen_mus_lower[ev_lower]!r})"
            )
        seen_mus_lower[ev_lower] = ev_name
        raw_fn = _field_last(blk, "Filename")
        if raw_fn is None:
            raise MediaExportError(f"Music.ini: MusicTrack {ev_name!r} missing Filename")
        _stem, canonical_fn = _resolve_audio_filename(raw_fn, ".mp3", f"MusicTrack {ev_name}")
        kind = track_kinds.get(canonical_fn)
        if kind is None:
            raise MediaExportError(f"Music.ini: unknown track kind for {raw_fn!r}")
        vol_raw = _field_last(blk, "Volume")
        volume = _parse_int(vol_raw, "Volume", f"MusicTrack {ev_name}") if vol_raw is not None else def_mus_vol
        if volume < 0:
            raise MediaExportError(f"Music.ini: MusicTrack {ev_name!r} negative Volume {volume}")
        music[ev_name] = {
            "file": f"audio/music/{canonical_fn}",
            "filename": canonical_fn,
            "kind": kind,
            "volume": volume,
        }

    # 6. MiscAudio.ini (cross-checked against SoundEffects.ini)
    misc_blocks = [b for b in _parse_ini_safe(src_map["Data/INI/MiscAudio.ini"], "MiscAudio.ini") if b.type.lower() == "miscaudio"]
    if len(misc_blocks) != 1:
        raise MediaExportError(f"expected exactly 1 MiscAudio block, got {len(misc_blocks)}")
    mb = misc_blocks[0]
    misc_audio: Dict[str, str] = {}
    seen_misc_lower: Dict[str, str] = {}
    for key, vals in mb.fields.items():
        kl = key.lower()
        if kl in seen_misc_lower:
            raise MediaExportError(
                f"MiscAudio.ini: ambiguous case-variant duplicate key {key!r} vs {seen_misc_lower[kl]!r}"
            )
        seen_misc_lower[kl] = key
        if not vals:
            raise MediaExportError(f"MiscAudio.ini: key {key!r} has empty value")
        for val in vals:
            t_check = val.strip()
            if not t_check or t_check not in sound_effects:
                raise MediaExportError(
                    f"MiscAudio.ini: key {key!r} references missing AudioEvent {t_check!r}"
                )
        misc_audio[key] = vals[-1].strip()

    # Optional cross-check against exported on-disk audio file paths
    if avail_set is not None:
        for ev_name, entry in sound_effects.items():
            for rel_file in entry["files"]:  # type: ignore[union-attr]
                if rel_file not in avail_set:
                    raise MediaExportError(
                        f"AudioEvent {ev_name!r} references missing file {rel_file!r}"
                    )
        for ev_name, entry in speech.items():
            rel_file = str(entry["file"])
            if rel_file not in avail_set:
                raise MediaExportError(
                    f"DialogEvent {ev_name!r} references missing file {rel_file!r}"
                )
        for ev_name, entry in music.items():
            rel_file = str(entry["file"])
            if rel_file not in avail_set:
                raise MediaExportError(
                    f"MusicTrack {ev_name!r} references missing file {rel_file!r}"
                )

    return {
        "eva": dict(sorted(eva.items(), key=lambda kv: kv[0])),
        "misc_audio": dict(sorted(misc_audio.items(), key=lambda kv: kv[0])),
        "music": dict(sorted(music.items(), key=lambda kv: kv[0])),
        "schema_version": 1,
        "settings": dict(sorted(settings.items(), key=lambda kv: kv[0])),
        "sound_effects": dict(sorted(sound_effects.items(), key=lambda kv: kv[0])),
        "speech": dict(sorted(speech.items(), key=lambda kv: kv[0])),
    }


def export_audio_events(
    data_out: Path,
    *,
    ini_files: Optional[Mapping[str, str]] = None,
    available_audio_files: Optional[Collection[str]] = None,
) -> Dict[str, object]:
    """Build and write canonical ``<data_out>/audio_events.data``."""
    try:
        out_path = Path(data_out) / "audio_events.data"
    except (OSError, ValueError, TypeError) as exc:
        raise MediaExportError(f"invalid audio_events output path {data_out!r}: {exc}") from exc
    data = build_audio_events_data(
        ini_files=ini_files,
        available_audio_files=available_audio_files,
    )
    json_bytes = _dump_json(data)
    _write_bytes(out_path, json_bytes)
    return {
        "audio_events_sha256": hashlib.sha256(json_bytes).hexdigest(),
        "eva_count": len(data["eva"]),  # type: ignore[arg-type]
        "misc_audio_count": len(data["misc_audio"]),  # type: ignore[arg-type]
        "music_count": len(data["music"]),  # type: ignore[arg-type]
        "sound_effects_count": len(data["sound_effects"]),  # type: ignore[arg-type]
        "speech_count": len(data["speech"]),  # type: ignore[arg-type]
    }


# ---------------------------------------------------------------------------
# Fonts & Licenses exporter
# ---------------------------------------------------------------------------

def _find_font_file(filename: str, search_dirs: Sequence[Path]) -> Optional[Path]:
    target_lower = filename.lower()
    for d in search_dirs:
        try:
            dir_path = Path(d)
            if not dir_path.is_dir():
                continue
            matches = sorted(
                (p for p in dir_path.iterdir() if p.is_file() and p.name.lower() == target_lower),
                key=lambda p: (0 if p.name == filename else 1, p.name),
            )
            if matches:
                return matches[0]
        except (OSError, ValueError, TypeError) as exc:
            raise MediaExportError(f"failed scanning font directory {d!r}: {exc}") from exc
    return None


def export_fonts_and_licenses(
    assets_out: Path,
    licenses_out: Path,
    *,
    font_search_dirs: Optional[Sequence[Path]] = None,
    license_source: Optional[Path] = None,
    require_all_fonts: bool = False,
) -> Dict[str, object]:
    """Copy validated DejaVu Sans ``.ttf`` fonts and write pure-LF ``LICENSE-DejaVu.txt``."""
    try:
        fonts_dir = Path(assets_out) / "fonts"
        lic_dir = Path(licenses_out)
    except (TypeError, ValueError) as exc:
        raise MediaExportError(f"invalid font/license output path: {exc}") from exc
    if font_search_dirs is not None:
        if (
            not isinstance(font_search_dirs, Collection)
            or isinstance(font_search_dirs, (str, bytes, bytearray, Mapping))
        ):
            raise MediaExportError("font_search_dirs must be a sequence/collection of paths")
        dirs = tuple(font_search_dirs)
    else:
        dirs = DEFAULT_FONT_SEARCH_DIRS
    copied_fonts: Dict[str, Dict[str, object]] = {}

    for src_name, dst_name, required in FONT_SPECS:
        found = _find_font_file(src_name, dirs)
        if found is None:
            if required or require_all_fonts:
                raise MediaExportError(
                    f"required font {src_name!r} not found in {[str(d) for d in dirs]}"
                )
            continue
        raw = _read_bounded(found, MAX_FONT_FILE_BYTES, f"font {src_name}")
        validate_ttf_bytes(raw)
        rel_out = f"fonts/{dst_name}"
        _write_bytes(fonts_dir / dst_name, raw)
        copied_fonts[rel_out] = {
            "bytes": len(raw),
            "sha256": hashlib.sha256(raw).hexdigest(),
            "source": src_name,
        }

    if license_source is not None:
        lic_raw = _read_bounded(license_source, 1024 * 1024, "font license")
        if b"\x00" in lic_raw:
            raise MediaExportError("font license contains embedded NUL byte")
        try:
            lic_text = lic_raw.decode("utf-8", errors="strict").replace("\r\n", "\n").replace("\r", "\n")
        except UnicodeDecodeError as exc:
            raise MediaExportError(f"font license is not valid UTF-8: {exc}") from exc
        if not lic_text.strip():
            raise MediaExportError("font license file is empty")
        if not lic_text.endswith("\n"):
            lic_text += "\n"
    else:
        lic_text = DEJAVU_LICENSE_TEXT

    lic_bytes = lic_text.encode("utf-8")
    _write_bytes(lic_dir / "LICENSE-DejaVu.txt", lic_bytes)

    return {
        "fonts": dict(sorted(copied_fonts.items(), key=lambda kv: kv[0])),
        "fonts_count": len(copied_fonts),
        "license_sha256": hashlib.sha256(lic_bytes).hexdigest(),
    }
