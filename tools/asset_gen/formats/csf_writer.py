"""Clean-room SAGE CSF v3 binary and Generals.str text string-table writers.

Verified against Core/GameEngine/Source/GameClient/GameText.cpp:
- CSF_ID             = ('C'<<24)|('S'<<16)|('F'<<8)|' '  (bytes b" FSC")
- CSF_LABEL          = ('L'<<24)|('B'<<16)|('L'<<8)|' '  (bytes b" LBL")
- CSF_STRING         = ('S'<<24)|('T'<<16)|('R'<<8)|' '  (bytes b" RTS")
- CSF_STRINGWITHWAVE = ('S'<<24)|('T'<<16)|('R'<<8)|'W'  (bytes b"WRTS")
- CSF_VERSION        = 3
- String characters are UTF-16LE with bitwise NOT (~code_unit) on every 16-bit unit.
"""

from __future__ import annotations

import struct
from pathlib import Path
from typing import Iterable, List, Mapping, Optional, Tuple, Union

CSF_ID = (ord("C") << 24) | (ord("S") << 16) | (ord("F") << 8) | ord(" ")
CSF_LABEL = (ord("L") << 24) | (ord("B") << 16) | (ord("L") << 8) | ord(" ")
CSF_STRING = (ord("S") << 24) | (ord("T") << 16) | (ord("R") << 8) | ord(" ")
CSF_STRINGWITHWAVE = (ord("S") << 24) | (ord("T") << 16) | (ord("R") << 8) | ord("W")
CSF_VERSION = 3

StringEntry = Union[Tuple[str, str], Tuple[str, str, Optional[str]]]
EntriesInput = Union[Mapping[str, Union[str, Tuple[str, Optional[str]]]], Iterable[StringEntry]]


def _normalize_entries(entries: EntriesInput) -> List[Tuple[str, str, Optional[str]]]:
    result: List[Tuple[str, str, Optional[str]]] = []
    if isinstance(entries, Mapping):
        for label, val in entries.items():
            if isinstance(val, tuple):
                text, wave = val
                result.append((str(label), str(text), str(wave) if wave else None))
            else:
                result.append((str(label), str(val), None))
    else:
        for item in entries:
            if len(item) == 2:
                label, text = item
                result.append((str(label), str(text), None))
            elif len(item) == 3:
                label, text, wave = item
                result.append((str(label), str(text), str(wave) if wave else None))
            else:
                raise ValueError(f"Expected (label, text) or (label, text, wave), got {item!r}")
    return result


def write_str(path: Union[Path, str], entries: EntriesInput) -> None:
    """Write a plain-text ``Generals.str`` localization table."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    normalized = _normalize_entries(entries)

    lines: List[str] = []
    for label, text, _ in normalized:
        escaped = text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
        lines.append(f"{label}\n\"{escaped}\"\nEND\n")
    out_path.write_text("\n".join(lines), encoding="utf-8")


def write_csf(path: Union[Path, str], entries: EntriesInput, lang_id: int = 0) -> None:
    """Write a binary SAGE CSF v3 localization file."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    normalized = _normalize_entries(entries)

    with out_path.open("wb") as fp:
        num = len(normalized)
        fp.write(struct.pack("<6I", CSF_ID, CSF_VERSION, num, num, 0, int(lang_id)))
        for label, text, wave in normalized:
            label_bytes = label.encode("latin-1")
            fp.write(struct.pack("<3I", CSF_LABEL, 1, len(label_bytes)))
            fp.write(label_bytes)

            raw_utf16 = text.encode("utf-16-le")
            num_chars = len(raw_utf16) // 2
            obfuscated = bytes(b ^ 0xFF for b in raw_utf16)

            tag = CSF_STRINGWITHWAVE if wave else CSF_STRING
            fp.write(struct.pack("<2I", tag, num_chars))
            if obfuscated:
                fp.write(obfuscated)
            if wave:
                wave_bytes = wave.encode("latin-1")
                fp.write(struct.pack("<I", len(wave_bytes)))
                fp.write(wave_bytes)


def read_csf(path: Union[Path, str]) -> Tuple[int, List[Tuple[str, str, Optional[str]]]]:
    """Read a binary SAGE CSF v3 file back into ``(lang_id, [(label, text, wave), ...])``."""
    data = Path(path).read_bytes()
    pos = 0
    cid, version, num_labels, _num_strings, _skip, lang_id = struct.unpack_from("<6I", data, pos)
    pos += 24
    if cid != CSF_ID:
        raise ValueError(f"Invalid CSF magic: 0x{cid:08X}")
    if version != CSF_VERSION:
        raise ValueError(f"Unsupported CSF version: {version}")

    entries: List[Tuple[str, str, Optional[str]]] = []
    for _ in range(num_labels):
        lbl_tag, count, lbl_len = struct.unpack_from("<3I", data, pos)
        pos += 12
        if lbl_tag != CSF_LABEL:
            raise ValueError(f"Invalid CSF label tag: 0x{lbl_tag:08X}")
        label = data[pos : pos + lbl_len].decode("latin-1")
        pos += lbl_len

        first_text = ""
        first_wave: Optional[str] = None
        for idx in range(count):
            str_tag, num_chars = struct.unpack_from("<2I", data, pos)
            pos += 8
            if str_tag not in (CSF_STRING, CSF_STRINGWITHWAVE):
                raise ValueError(f"Invalid CSF string tag: 0x{str_tag:08X}")
            byte_len = num_chars * 2
            obf = data[pos : pos + byte_len]
            pos += byte_len
            decoded = bytes(b ^ 0xFF for b in obf).decode("utf-16-le")
            wave: Optional[str] = None
            if str_tag == CSF_STRINGWITHWAVE:
                (wave_len,) = struct.unpack_from("<I", data, pos)
                pos += 4
                wave = data[pos : pos + wave_len].decode("latin-1")
                pos += wave_len
            if idx == 0:
                first_text = decoded
                first_wave = wave
        entries.append((label, first_text, first_wave))

    return lang_id, entries
