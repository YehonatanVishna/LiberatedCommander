"""Clean-room SAGE DataChunk ('CkMp') binary writer and reader.

Matches Generations/Zero Hour DataChunk.cpp wire layout:
- Header: b"CkMp", int32 symbol_count
- Symbol table: uint8 name_len, raw ascii bytes, uint32 id (1-based)
- Chunk header: uint32 id, uint16 version, int32 data_size
- Dict: uint16 count, then for each entry:
    int32 ((toc_id << 8) | (dict_type & 0xFF))
    value payload (BOOL=1B, INT=4B, REAL=4B, ASCII=u16 len + bytes, UNICODE=u16 chars + UTF-16LE bytes)
"""

from __future__ import annotations

import io
import struct
from dataclasses import dataclass
from typing import Any, Dict, Iterable, List, Mapping, Optional, Sequence, Tuple, Union

DICT_BOOL = 0
DICT_INT = 1
DICT_REAL = 2
DICT_ASCIISTRING = 3
DICT_UNICODESTRING = 4


@dataclass(frozen=True)
class UnicodeValue:
    """Explicit wrapper marking a Python str as DICT_UNICODESTRING."""

    text: str


DictEntry = Tuple[str, int, Any]
DictLike = Union[Mapping[str, Any], Sequence[DictEntry]]


class _ChunkFrame:
    __slots__ = ("label", "chunk_id", "version", "buf")

    def __init__(self, label: str, chunk_id: int, version: int) -> None:
        self.label = label
        self.chunk_id = chunk_id
        self.version = version
        self.buf = io.BytesIO()


class DataChunkWriter:
    """Incremental builder for SAGE DataChunk ('CkMp') binary files."""

    def __init__(self) -> None:
        self._symbols: Dict[str, int] = {}
        self._id_to_name: List[str] = []
        self._root = io.BytesIO()
        self._stack: List[_ChunkFrame] = []

    def intern(self, name: str) -> int:
        """Return the 1-based TOC symbol ID for ``name``, allocating if new."""
        if name in self._symbols:
            return self._symbols[name]
        encoded = name.encode("latin-1")
        if len(encoded) > 255:
            raise ValueError(f"TOC symbol name exceeds 255 bytes: {name!r}")
        sym_id = len(self._id_to_name) + 1
        self._symbols[name] = sym_id
        self._id_to_name.append(name)
        return sym_id

    @property
    def _stream(self) -> io.BytesIO:
        return self._stack[-1].buf if self._stack else self._root

    def begin_chunk(self, label: str, version: int) -> None:
        """Open a new chunk (may be nested inside another chunk)."""
        sym_id = self.intern(label)
        self._stack.append(_ChunkFrame(label, sym_id, int(version)))

    def end_chunk(self) -> None:
        """Close the innermost open chunk and emit it into its parent stream."""
        if not self._stack:
            raise RuntimeError("No open chunk to close")
        frame = self._stack.pop()
        payload = frame.buf.getvalue()
        parent = self._stream
        parent.write(struct.pack("<IHi", frame.chunk_id, frame.version, len(payload)))
        parent.write(payload)

    def chunk(self, label: str, version: int, body_bytes: bytes) -> None:
        """Write a complete chunk directly from raw ``body_bytes``."""
        sym_id = self.intern(label)
        out = self._stream
        out.write(struct.pack("<IHi", sym_id, int(version), len(body_bytes)))
        out.write(body_bytes)

    def write_bytes(self, data: bytes) -> None:
        self._stream.write(data)

    def write_byte(self, value: int) -> None:
        self._stream.write(struct.pack("<B", int(value) & 0xFF))

    def write_bool(self, value: bool) -> None:
        self._stream.write(struct.pack("<B", 1 if value else 0))

    def write_int(self, value: int) -> None:
        self._stream.write(struct.pack("<i", int(value)))

    def write_uint(self, value: int) -> None:
        self._stream.write(struct.pack("<I", int(value) & 0xFFFFFFFF))

    def write_real(self, value: float) -> None:
        self._stream.write(struct.pack("<f", float(value)))

    def write_ascii(self, text: str) -> None:
        raw = text.encode("latin-1")
        if len(raw) > 0xFFFF:
            raise ValueError(f"ASCII string exceeds 65535 bytes: len={len(raw)}")
        self._stream.write(struct.pack("<H", len(raw)))
        self._stream.write(raw)

    def write_unicode(self, text: str) -> None:
        raw = text.encode("utf-16-le")
        num_chars = len(raw) // 2
        if num_chars > 0xFFFF:
            raise ValueError(f"Unicode string exceeds 65535 code units: len={num_chars}")
        self._stream.write(struct.pack("<H", num_chars))
        self._stream.write(raw)

    def write_name_key(self, name: str) -> None:
        """Write a SAGE NameKey reference encoded as ``(toc_id << 8) | DICT_ASCIISTRING``."""
        sym_id = self.intern(name)
        packed = (sym_id << 8) | DICT_ASCIISTRING
        self.write_int(packed)

    @staticmethod
    def _normalize_dict_entries(entries: DictLike) -> List[DictEntry]:
        normalized: List[DictEntry] = []
        if isinstance(entries, Mapping):
            for key, val in entries.items():
                if isinstance(val, tuple) and len(val) == 2 and isinstance(val[0], int):
                    normalized.append((key, val[0], val[1]))
                elif isinstance(val, UnicodeValue):
                    normalized.append((key, DICT_UNICODESTRING, val.text))
                elif isinstance(val, bool):
                    normalized.append((key, DICT_BOOL, val))
                elif isinstance(val, int):
                    normalized.append((key, DICT_INT, val))
                elif isinstance(val, float):
                    normalized.append((key, DICT_REAL, val))
                elif isinstance(val, str):
                    normalized.append((key, DICT_ASCIISTRING, val))
                else:
                    raise TypeError(f"Unsupported Dict value type for key {key!r}: {type(val)!r}")
        else:
            for item in entries:
                key, dtype, val = item
                normalized.append((key, int(dtype), val))
        return normalized

    def write_dict(self, entries: DictLike) -> None:
        """Write a SAGE Dict key-value table."""
        items = self._normalize_dict_entries(entries)
        if len(items) > 0xFFFF:
            raise ValueError(f"Dict exceeds 65535 entries: len={len(items)}")
        self._stream.write(struct.pack("<H", len(items)))
        for key, dtype, val in items:
            sym_id = self.intern(key)
            key_and_type = (sym_id << 8) | (dtype & 0xFF)
            self.write_int(key_and_type)
            if dtype == DICT_BOOL:
                self.write_bool(bool(val))
            elif dtype == DICT_INT:
                self.write_int(int(val))
            elif dtype == DICT_REAL:
                self.write_real(float(val))
            elif dtype == DICT_ASCIISTRING:
                self.write_ascii(str(val))
            elif dtype == DICT_UNICODESTRING:
                if isinstance(val, UnicodeValue):
                    self.write_unicode(val.text)
                else:
                    self.write_unicode(str(val))
            else:
                raise ValueError(f"Unknown Dict type {dtype} for key {key!r}")

    def to_bytes(self) -> bytes:
        """Serialize the complete DataChunk file (TOC + top-level chunks)."""
        if self._stack:
            labels = [f.label for f in self._stack]
            raise RuntimeError(f"Unclosed DataChunk(s) remain on stack: {labels}")

        out = io.BytesIO()
        out.write(b"CkMp")
        out.write(struct.pack("<i", len(self._id_to_name)))
        for idx, name in enumerate(self._id_to_name, start=1):
            raw = name.encode("latin-1")
            out.write(struct.pack("<B", len(raw)))
            out.write(raw)
            out.write(struct.pack("<I", idx))
        out.write(self._root.getvalue())
        return out.getvalue()


class DataChunkReader:
    """Reader for SAGE DataChunk ('CkMp') binary buffers (used for tests/validation)."""

    def __init__(self, data: bytes) -> None:
        self._data = bytes(data)
        self._pos = 0
        self._id_to_name: Dict[int, str] = {}
        self._stack: List[Tuple[str, int, int, int]] = []  # (label, version, size, end_pos)
        self._read_toc()

    def _read_raw(self, n: int) -> bytes:
        if n < 0:
            raise ValueError(f"negative read length {n}")
        if self._pos + n > len(self._data):
            raise EOFError(f"Attempted to read {n} bytes at offset {self._pos} (len={len(self._data)})")
        chunk = self._data[self._pos : self._pos + n]
        self._pos += n
        return chunk

    def _read_toc(self) -> None:
        magic = self._read_raw(4)
        if magic != b"CkMp":
            raise ValueError(f"Invalid DataChunk magic: {magic!r}")
        (count,) = struct.unpack("<i", self._read_raw(4))
        for _ in range(count):
            (name_len,) = struct.unpack("<B", self._read_raw(1))
            name = self._read_raw(name_len).decode("latin-1")
            (sym_id,) = struct.unpack("<I", self._read_raw(4))
            self._id_to_name[sym_id] = name

    @property
    def symbols(self) -> Dict[int, str]:
        return dict(self._id_to_name)

    def eof(self) -> bool:
        return self._pos >= len(self._data)

    def at_end_of_chunk(self) -> bool:
        if not self._stack:
            return self.eof()
        return self._pos >= self._stack[-1][3]

    def open_chunk(self) -> Tuple[str, int, int]:
        sym_id, version, size = struct.unpack("<IHi", self._read_raw(10))
        if sym_id not in self._id_to_name:
            raise KeyError(f"Unknown chunk symbol ID: {sym_id}")
        label = self._id_to_name[sym_id]
        if size < 0:
            raise ValueError(f"negative chunk size {size} for chunk {label!r}")
        end_pos = self._pos + size
        if end_pos > len(self._data):
            raise EOFError(f"Chunk {label!r} extends past EOF ({end_pos} > {len(self._data)})")
        if self._stack and end_pos > self._stack[-1][3]:
            raise ValueError(f"chunk {label!r} extends past parent chunk end")
        self._stack.append((label, version, size, end_pos))
        return label, version, size

    def close_chunk(self) -> None:
        if not self._stack:
            raise RuntimeError("No open chunk to close")
        _, _, _, end_pos = self._stack.pop()
        if self._pos < end_pos:
            self._pos = end_pos
        elif self._pos > end_pos:
            raise RuntimeError(f"Read past end of chunk ({self._pos} > {end_pos})")

    def read_bytes(self, n: int) -> bytes:
        return self._read_raw(n)

    def read_remaining(self) -> bytes:
        if not self._stack:
            return self._read_raw(len(self._data) - self._pos)
        remaining = self._stack[-1][3] - self._pos
        return self._read_raw(remaining)

    def read_byte(self) -> int:
        return struct.unpack("<B", self._read_raw(1))[0]

    def read_bool(self) -> bool:
        return self.read_byte() != 0

    def read_int(self) -> int:
        return struct.unpack("<i", self._read_raw(4))[0]

    def read_uint(self) -> int:
        return struct.unpack("<I", self._read_raw(4))[0]

    def read_real(self) -> float:
        return struct.unpack("<f", self._read_raw(4))[0]

    def read_ascii(self) -> str:
        (length,) = struct.unpack("<H", self._read_raw(2))
        return self._read_raw(length).decode("latin-1")

    def read_unicode(self) -> str:
        (num_chars,) = struct.unpack("<H", self._read_raw(2))
        return self._read_raw(num_chars * 2).decode("utf-16-le")

    def read_name_key(self) -> str:
        key_and_type = self.read_int()
        dtype = key_and_type & 0xFF
        if dtype != DICT_ASCIISTRING:
            raise ValueError(f"Expected DICT_ASCIISTRING name key type, got {dtype}")
        sym_id = (key_and_type >> 8) & 0xFFFFFF
        return self._id_to_name[sym_id]

    def read_dict(self) -> Dict[str, Tuple[int, Any]]:
        (count,) = struct.unpack("<H", self._read_raw(2))
        result: Dict[str, Tuple[int, Any]] = {}
        for _ in range(count):
            key_and_type = self.read_int()
            dtype = key_and_type & 0xFF
            sym_id = (key_and_type >> 8) & 0xFFFFFF
            key = self._id_to_name[sym_id]
            if dtype == DICT_BOOL:
                val: Any = self.read_bool()
            elif dtype == DICT_INT:
                val = self.read_int()
            elif dtype == DICT_REAL:
                val = self.read_real()
            elif dtype == DICT_ASCIISTRING:
                val = self.read_ascii()
            elif dtype == DICT_UNICODESTRING:
                val = self.read_unicode()
            else:
                raise ValueError(f"Unknown Dict value type {dtype} for key {key!r}")
            result[key] = (dtype, val)
        return result

    def read_dict_values(self) -> Dict[str, Any]:
        return {k: v for k, (_, v) in self.read_dict().items()}
