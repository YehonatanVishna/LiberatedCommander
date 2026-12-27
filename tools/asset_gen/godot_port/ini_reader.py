# SPDX-License-Identifier: GPL-3.0-or-later
"""SAGE-style INI parser for LiberatedCommander's generator-emitted INI text.

Parses both `Key = Value` fields (allowing repeated keys such as `Science = ...`)
and nested `BlockType name... ... End` blocks (including bare subblocks like
`ArmorSet` or `CreateDebris`). Numeric values are exposed via exact `Decimal`
helpers (never binary floats) and percentage/duration helpers follow the exact
C++ INI conversions verified in Phase 0 spec freeze.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from decimal import Decimal, DecimalException, InvalidOperation, ROUND_CEILING
from typing import Dict, Iterable, List, Optional


class IniParseError(ValueError):
    pass


# SAGE keys that open nested `... End` blocks using `Key = ModuleType ModuleTag` syntax
# (unlike single-line fields such as `Locomotor = SET_NORMAL LocoTank` which have no `End`).
MODULE_BLOCK_KEYS = frozenset({"Behavior", "Body", "Draw", "ClientUpdate", "ConditionState"})

# Bare (no '=') inline record lines whose first token is followed by free-form data
# with no closing `End` (e.g. `LODPreset Low P3 500 GF2 128` in GameLODPresets.ini).
INLINE_RECORD_KEYS = frozenset({"LODPreset"})

# Standalone bare tokens with no `=` and no payload that are fields, not blocks
# (e.g. `Blank` markers inside `Credits ... End` in Credits.ini).
INLINE_BARE_TOKENS = frozenset({"Blank"})


@dataclass
class IniBlock:
    type: str
    name: str = ""
    line: int = 0
    fields: Dict[str, List[str]] = field(default_factory=dict)
    children: List["IniBlock"] = field(default_factory=list)

    def get(self, key: str, default: Optional[str] = None) -> Optional[str]:
        vals = self.fields.get(key)
        return vals[-1] if vals else default

    def get_all(self, key: str) -> List[str]:
        return list(self.fields.get(key, []))

    def get_decimal(self, key: str, default: Decimal = Decimal(0)) -> Decimal:
        raw = self.get(key)
        if raw is None:
            return default
        return parse_decimal(raw)

    def get_int(self, key: str, default: int = 0) -> int:
        raw = self.get(key)
        if raw is None:
            return default
        return parse_int(raw)

    def get_bool(self, key: str, default: bool = False) -> bool:
        raw = self.get(key)
        if raw is None:
            return default
        up = raw.strip().lower()
        if up in ("yes", "true", "1"):
            return True
        if up in ("no", "false", "0"):
            return False
        raise IniParseError(f"line {self.line}: {self.type} {self.name} key {key} invalid bool {raw!r}")

    def child(self, block_type: str) -> Optional["IniBlock"]:
        for c in self.children:
            if c.type == block_type:
                return c
        return None

    def children_of(self, block_type: str) -> List["IniBlock"]:
        return [c for c in self.children if c.type == block_type]

    def module_blocks(self) -> List["IniBlock"]:
        """Returns nested Behavior/Body/Draw/ClientUpdate module blocks (module class in name)."""
        return [c for c in self.children if c.type in ("Behavior", "Body", "Draw", "ClientUpdate")]

    def module_class_name(self) -> str:
        return self.name.split()[0] if self.name else ""


# Plain ASCII decimal integer grammar (matches SAGE INI::scanInt token shape).
_PLAIN_INT_RE = re.compile(r"[+-]?[0-9]+")
_MAX_INT_DIGITS = 20
# Plain ASCII decimal/scientific grammar matching C++ ASCII scanReal (no PEP 515
# underscores, no Unicode decimal digits like Arabic-Indic/fullwidth).
_PLAIN_DECIMAL_RE = re.compile(r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?")
_MAX_DECIMAL_LEN = 64
_MAX_DECIMAL_EXP = 100
# Upper bound for duration conversions (~31.7 years in ms): rejects huge exponents
# in O(1) instead of letting Decimal expand enormous integers.
_MAX_DURATION_MS = Decimal("1e9")


def parse_decimal(raw: str) -> Decimal:
    s = raw.strip()
    if s.endswith("%"):
        s = s[:-1].strip()
    if len(s) > _MAX_DECIMAL_LEN or not _PLAIN_DECIMAL_RE.fullmatch(s):
        raise IniParseError(f"invalid decimal value {raw!r}")
    try:
        d = Decimal(s)
    except (InvalidOperation, ValueError) as exc:
        raise IniParseError(f"invalid decimal value {raw!r}") from exc
    if not d.is_finite() or abs(d.adjusted()) > _MAX_DECIMAL_EXP:
        raise IniParseError(f"non-finite or out-of-range decimal value {raw!r}")
    return d


def parse_percent(raw: str) -> Decimal:
    """Converts SAGE percent string (`50`, `50%`, `50.0%`) to exact Decimal fraction (`0.5`).

    Matches C++ `INI::scanPercentToReal` = `scanReal / 100` (percent is always scaled).
    """
    s = raw.strip()
    if s.endswith("%"):
        s = s[:-1].strip()
    try:
        return parse_decimal(s) / Decimal(100)
    except IniParseError:
        raise
    except (DecimalException, OverflowError, ValueError) as exc:
        raise IniParseError(f"invalid percent value {raw!r}") from exc


def parse_int(raw: str) -> int:
    s = raw.strip()
    if not _PLAIN_INT_RE.fullmatch(s):
        raise IniParseError(f"invalid integer value {raw!r}")
    digits = s.lstrip("+-")
    if len(digits) > _MAX_INT_DIGITS:
        raise IniParseError(f"integer value too long {raw!r}")
    return int(s)


def parse_duration_ms_ceil_ticks(raw_ms: str, ticks_per_second: int = 30) -> int:
    """Matches C++ INI::parseDurationUnsignedInt: ceil(ms * LOGICFRAMES_PER_SECOND / 1000)."""
    ms = parse_decimal(raw_ms)
    try:
        if ms.copy_abs() > _MAX_DURATION_MS:
            raise IniParseError(f"duration value out of range {raw_ms!r}")
        num = ms * Decimal(ticks_per_second)
        return int((num / Decimal(1000)).to_integral_value(rounding=ROUND_CEILING))
    except IniParseError:
        raise
    except (InvalidOperation, DecimalException, OverflowError, ValueError) as exc:
        raise IniParseError(f"invalid duration value {raw_ms!r}") from exc


def parse_duration_ms_real_ticks(raw_ms: str, ticks_per_second: int = 30) -> Decimal:
    """Matches C++ INI::parseDurationReal: exact frame Real `ms * ticks_per_second / 1000` (no ceil)."""
    ms = parse_decimal(raw_ms)
    try:
        if ms.copy_abs() > _MAX_DURATION_MS:
            raise IniParseError(f"duration value out of range {raw_ms!r}")
        return (ms * Decimal(ticks_per_second)) / Decimal(1000)
    except IniParseError:
        raise
    except (InvalidOperation, DecimalException, OverflowError, ValueError) as exc:
        raise IniParseError(f"invalid duration value {raw_ms!r}") from exc


def strip_inline_comment(line: str) -> str:
    """Strip SAGE INI comments: only `;` outside double quotes starts a comment.

    Matches C++ INI reader semantics: `//` is NOT a comment (so URLs survive)
    and backslashes do NOT escape quotes inside strings.
    """
    in_quote = False
    for i, ch in enumerate(line):
        if ch == '"':
            in_quote = not in_quote
        elif ch == ";" and not in_quote:
            return line[:i]
    return line


def parse_ini(text: str) -> List[IniBlock]:
    root = IniBlock(type="__root__", name="", line=0)
    stack: List[IniBlock] = [root]

    for lineno, raw_line in enumerate(text.splitlines(), start=1):
        cleaned = strip_inline_comment(raw_line).strip()
        if not cleaned:
            continue
        if cleaned.lower() == "end":
            if len(stack) <= 1:
                raise IniParseError(f"line {lineno}: unmatched End")
            stack.pop()
            continue
        if "=" in cleaned:
            key, val = cleaned.split("=", 1)
            key = key.strip()
            val = val.strip()
            if not key:
                raise IniParseError(f"line {lineno}: empty key in {cleaned!r}")
            if key in MODULE_BLOCK_KEYS:
                blk = IniBlock(type=key, name=val, line=lineno)
                stack[-1].children.append(blk)
                stack.append(blk)
            else:
                stack[-1].fields.setdefault(key, []).append(val)
            continue
        else:
            parts = cleaned.split(None, 1)
            first = parts[0]
            if first in INLINE_RECORD_KEYS:
                value = parts[1].strip() if len(parts) > 1 else ""
                stack[-1].fields.setdefault(first, []).append(value)
                continue
            if cleaned in INLINE_BARE_TOKENS:
                stack[-1].fields.setdefault(cleaned, []).append("")
                continue
            btype = first
            bname = parts[1].strip() if len(parts) > 1 else ""
            # Strip surrounding quotes on names like "Foo Bar" if present.
            if len(bname) >= 2 and bname[0] == '"' and bname[-1] == '"':
                bname = bname[1:-1]
            blk = IniBlock(type=btype, name=bname, line=lineno)
            stack[-1].children.append(blk)
            stack.append(blk)

    if len(stack) != 1:
        open_blocks = ", ".join(f"{b.type} {b.name} (line {b.line})" for b in stack[1:])
        raise IniParseError(f"unclosed blocks at EOF: {open_blocks}")
    if root.fields:
        global_block = IniBlock(type="GlobalFields", name="", line=0, fields=root.fields)
        return [global_block] + root.children
    return root.children


def blocks_of_type(blocks: Iterable[IniBlock], block_type: str) -> List[IniBlock]:
    return [b for b in blocks if b.type == block_type]


def index_by_name(blocks: Iterable[IniBlock], block_type: Optional[str] = None) -> Dict[str, IniBlock]:
    out: Dict[str, IniBlock] = {}
    for b in blocks:
        if block_type is not None and b.type != block_type:
            continue
        if b.name in out:
            raise IniParseError(f"duplicate {b.type} block name {b.name!r} (line {b.line} vs {out[b.name].line})")
        out[b.name] = b
    return out
