"""Clean-room EA/SAGE BIGF archive packer and index reader.

Verified against Core/GameEngine/Source/Common/System/BIGFileSystem.cpp:
- Header (16 bytes):
    char   identifier[4]     = b"BIGF"
    uint32 archiveFileSize   (little-endian, <I, must be < 2 GiB)
    uint32 numFiles          (big-endian, >I)
    uint32 firstEntryOffset  (big-endian, >I)
- Table entries (repeated numFiles times):
    uint32 fileOffset        (big-endian, >I)
    uint32 fileSize          (big-endian, >I)
    char   path[]            (lowercase, backslash-separated, NUL-terminated)
- Followed immediately by concatenated raw file payloads.
"""

from __future__ import annotations

import struct
from pathlib import Path
from typing import Dict, List, Sequence, Tuple, Union

FileEntryInput = Tuple[str, Union[Path, str, bytes, bytearray]]


def _normalize_archive_path(rel_path: str) -> str:
    cleaned = rel_path.replace("/", "\\").lstrip("\\").lower()
    if not cleaned:
        raise ValueError("Archive entry path cannot be empty")
    return cleaned


def pack_big(output_path: Union[Path, str], file_entries: Sequence[FileEntryInput]) -> int:
    """Pack ``file_entries`` into a BIGF archive at ``output_path``.

    Returns total archive byte size.
    """
    out_path = Path(output_path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    normalized: List[Tuple[bytes, bytes]] = []
    seen: set[bytes] = set()
    for rel_path, source in file_entries:
        arc_path = _normalize_archive_path(rel_path).encode("latin-1")
        if arc_path in seen:
            raise ValueError(f"Duplicate BIG archive entry path: {rel_path!r}")
        seen.add(arc_path)
        if isinstance(source, (bytes, bytearray)):
            payload = bytes(source)
        else:
            payload = Path(source).read_bytes()
        normalized.append((arc_path, payload))

    header_size = 16
    table_size = sum(8 + len(p) + 1 for p, _ in normalized)
    first_offset = header_size + table_size
    total_size = first_offset + sum(len(data) for _, data in normalized)

    if total_size >= 0x80000000:
        raise ValueError(f"BIGF archive size {total_size} exceeds signed 32-bit retail limit")

    with out_path.open("wb") as fp:
        fp.write(b"BIGF")
        fp.write(struct.pack("<I", total_size))
        fp.write(struct.pack(">II", len(normalized), first_offset))

        cur_offset = first_offset
        for arc_path, payload in normalized:
            fp.write(struct.pack(">II", cur_offset, len(payload)))
            fp.write(arc_path)
            fp.write(b"\x00")
            cur_offset += len(payload)

        for _, payload in normalized:
            fp.write(payload)

    return total_size


def read_big_index(path: Union[Path, str]) -> Dict[str, object]:
    """Read and parse the header and directory table of a BIGF archive."""
    p = Path(path)
    with p.open("rb") as fp:
        header = fp.read(16)
        if len(header) != 16:
            raise ValueError(f"Truncated BIG header in {p}")
        magic = header[:4]
        if magic != b"BIGF":
            raise ValueError(f"Invalid BIG magic {magic!r} in {p}")
        (archive_size,) = struct.unpack("<I", header[4:8])
        num_files, first_offset = struct.unpack(">II", header[8:16])

        entries: List[Tuple[str, int, int]] = []
        for _ in range(num_files):
            raw_hdr = fp.read(8)
            if len(raw_hdr) != 8:
                raise ValueError(f"Truncated BIG entry header in {p}")
            offset, size = struct.unpack(">II", raw_hdr)
            name_bytes = bytearray()
            while True:
                ch = fp.read(1)
                if not ch:
                    raise ValueError(f"Unterminated BIG entry filename in {p}")
                if ch == b"\x00":
                    break
                name_bytes.extend(ch)
            entries.append((name_bytes.decode("latin-1"), offset, size))

    return {
        "magic": magic,
        "archive_size": archive_size,
        "num_files": num_files,
        "first_offset": first_offset,
        "entries": entries,
    }


def read_big_entry(path: Union[Path, str], entry_path: str) -> bytes:
    """Read raw payload bytes for ``entry_path`` from a BIGF archive."""
    target = _normalize_archive_path(entry_path)
    index = read_big_index(path)
    for name, offset, size in index["entries"]:  # type: ignore[index]
        if name.lower() == target:
            with Path(path).open("rb") as fp:
                fp.seek(offset)
                return fp.read(size)
    raise KeyError(f"Entry not found in BIG archive {path}: {entry_path!r}")
