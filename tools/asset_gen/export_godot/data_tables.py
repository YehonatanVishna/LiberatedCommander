# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib exporter for all 15 LiberatedCommander Godot `.data` tables.

Builds typed, cross-reference-validated, trademark-clean, deterministic JSON tables
directly from the clean-room Python roster, INI generators, AI specs, string builder,
and W3D pivot hierarchy (no Pillow, no external libs, no subprocess in production code).

All failures raise `DataTablesExportError(ValueError)`.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import secrets
import stat
import tempfile
from collections.abc import Collection, Mapping
from decimal import Decimal, InvalidOperation, localcontext
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from tools.asset_gen import roster
from tools.asset_gen.export_godot.mapped_images import RESERVED_DEVICE_STEMS, STEM_RE
from tools.asset_gen.export_godot.w3d_reader import W3dReadError, read_w3d_file
from tools.asset_gen.godot_port import ini_reader
from tools.asset_gen.godot_port.command_overlay import (
    MAX_COMMAND_CARD_SLOTS,
    build_godot_command_overlay,
)
from tools.asset_gen.godot_port.power_params import (
    POWER_EFFECT_PARAMS,
    POWER_SCHEDULE_RULES,
    POWER_TARGETING_RULES,
    validate_power_params,
)
from tools.asset_gen.godot_port.spec_constants import PORT_DEFINED
from tools.asset_gen.godot_port.upgrade_effects import (
    CAPTURE_PARAMS,
    GODOT_EXTRA_STRINGS,
    PASSIVE_SCIENCE_EFFECTS,
    SCIENCE_CAMEO_BY_NAME,
    TRUTHFUL_DESC_OVERRIDES,
    UPGRADE_EFFECTS,
)
from tools.asset_gen.ini import gen_ini_combat, gen_ini_core, gen_ini_objects
from tools.asset_gen.models import gen_models
from tools.asset_gen.scripts import gen_scb
from tools.asset_gen.ui import gen_strings

DATA_SCHEMA_VERSION = 1

DATA_TABLE_FILENAMES: Tuple[str, ...] = (
    "ai_profiles.data",
    "armor.data",
    "commands.data",
    "factions.data",
    "fx.data",
    "gamedata.data",
    "input_defaults.data",
    "locomotors.data",
    "objects.data",
    "ocl.data",
    "powers.data",
    "sciences.data",
    "strings_en.data",
    "upgrades.data",
    "weapons.data",
)

# Exhaustive mapping from CommandButton `Command =` strings to Rust `UiCommandKind`.
UI_COMMAND_KIND_MAP: Dict[str, str] = {
    "ATTACK_MOVE": "AttackMove",
    "CANCEL_UNIT_BUILD": "CancelUnitBuild",
    "CANCEL_UPGRADE": "CancelUpgrade",
    "CAPTURE_BUILDING": "Capture",
    "DEPLOY_EMP_MINES": "DeployEMPMines",
    "DOZER_CONSTRUCT": "ConstructBuilding",
    "DOZER_CONSTRUCT_CANCEL": "CancelConstruction",
    "EVACUATE": "Evacuate",
    "EXIT_CONTAINER": "ExitContainer",
    "GUARD": "Guard",
    "NONE": "None",
    "OBJECT_UPGRADE": "ResearchObjectUpgrade",
    "PLACE_BEACON": "PlaceBeacon",
    "PLAYER_UPGRADE": "ResearchPlayerUpgrade",
    "PURCHASE_SCIENCE": "PurchaseScience",
    "SELL": "Sell",
    "SET_RALLY_POINT": "SetRallyPoint",
    "SPECIAL_POWER": "CastSpecialPower",
    "SPECIAL_POWER_FROM_SHORTCUT": "CastSpecialPowerShortcut",
    "STOP": "Stop",
    "UNIT_BUILD": "TrainUnit",
}

FORBIDDEN_TRADEMARK_RE = re.compile(
    r"(?:command[\s_.-]*(?:&|and)[\s_.-]*conquer|(?<![a-z0-9])c[\s_.-]*&[\s_.-]*c(?:(?![a-z])|(?=generals))|(?<![a-z])generals(?![a-z])|zero[\s_.-]*hour|electronic[\s_.-]*arts|(?<![a-z])ea[\s_.-]*games(?![a-z]))",
    re.IGNORECASE,
)
FORBIDDEN_VALUE_TRADEMARK_RE = re.compile(
    r"(?:command[\s_.-]*(?:&|and)[\s_.-]*conquer|(?<![a-z0-9])c[\s_.-]*&[\s_.-]*c(?:(?![a-z])|(?=generals))|generals|zero[\s_.-]*hour|electronic[\s_.-]*arts|(?<![a-z])ea[\s_.-]*games(?![a-z]))",
    re.IGNORECASE,
)
_MAP_ID_RE = re.compile(r"[A-Za-z0-9_-]{1,64}")

OMITTED_LEGACY_STRING_KEYS = frozenset({"GUI:Command&ConquerGenerals"})

_ASCII_INT_RE = re.compile(r"[+-]?[0-9]{1,12}")
_ASCII_DEC_RE = re.compile(r"[+-]?[0-9]{1,12}(?:\.[0-9]{1,12})?")
_ASCII_PERCENT_RE = re.compile(r"[+-]?[0-9]{1,12}(?:\.[0-9]{1,12})?%")
_LOCO_BOOL_FIELDS_LOWER = frozenset({"sticktoground"})
_LOCO_LIST_FIELDS_LOWER = frozenset({"surfaces"})
_LOCO_STR_FIELDS_LOWER = frozenset({"appearance", "groupmovementpriority", "zaxisbehavior"})
_CREDITS_STYLES = frozenset({"TITLE", "MINORTITLE", "NORMAL"})
_CREDITS_KEYS = frozenset(
    {
        "scrollrate",
        "scrollrateeveryframes",
        "scrolldown",
        "titlecolor",
        "minortitlecolor",
        "normalcolor",
        "style",
        "text",
    }
)
_SINGLE_INSTANCE_MODULES = frozenset(
    {
        "AutoDepositUpdate",
        "AutoHealBehavior",
        "SupplyWarehouseDockUpdate",
        "GarrisonContain",
        "TransportContain",
        "PhysicsBehavior",
        "LifetimeUpdate",
        "FXListDie",
        "CreateObjectDie",
        "ProductionUpdate",
        "DefaultProductionExitUpdate",
    }
)

_CAN_BUILD_UNITS = frozenset({"CoalitionDozer", "SyndicateDozer", "InsurgentWorker"})
_RADAR_UPGRADE_BY_SIDE: Dict[str, str] = {
    "America": "Upgrade_CoalitionRadar",
    "China": "Upgrade_SyndicateRadar",
    "GLA": "Upgrade_InsurgentRadar",
}


class DataTablesExportError(ValueError):
    """Typed error raised on any data-table build, validation, or write failure."""


# ---------------------------------------------------------------------------
# Generic helpers
# ---------------------------------------------------------------------------

def _validate_ascii_stem(raw_stem: str, kind: str) -> str:
    if not isinstance(raw_stem, str) or not raw_stem.isascii():
        raise DataTablesExportError(f"non-ASCII or invalid {kind} stem {raw_stem!r}")
    stem = raw_stem.lower()
    if not STEM_RE.fullmatch(stem) or stem in RESERVED_DEVICE_STEMS:
        raise DataTablesExportError(f"non-canonical or reserved {kind} stem {raw_stem!r}")
    return stem


def _validate_data_filename(filename: str) -> None:
    if not isinstance(filename, str) or not filename.isascii() or not filename.endswith(".data"):
        raise DataTablesExportError(f"invalid data table filename {filename!r}")
    _validate_ascii_stem(filename[:-5], "data table")


def _dump_json(obj: object, label: str) -> bytes:
    try:
        return json.dumps(
            obj,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError, OverflowError) as exc:
        raise DataTablesExportError(f"failed serializing {label}: {exc}") from exc


def _is_reparse_or_junction(path: Path) -> bool:
    if path.is_symlink():
        return True
    is_junc = getattr(os.path, "isjunction", None)
    if is_junc is not None:
        try:
            if is_junc(path):
                return True
        except (FileNotFoundError, NotADirectoryError):
            pass
        except OSError as exc:
            raise DataTablesExportError(f"failed inspecting path {path!r}: {exc}") from exc
    reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
    if reparse_flag:
        try:
            st = os.lstat(path)
            if getattr(st, "st_file_attributes", 0) & reparse_flag:
                return True
        except (FileNotFoundError, NotADirectoryError):
            pass
        except OSError as exc:
            raise DataTablesExportError(f"failed lstat on path {path!r}: {exc}") from exc
    return False


def _reject_symlink_or_junction(path: Path, label: str, *, check_ancestors: bool = True) -> None:
    if _is_reparse_or_junction(path):
        raise DataTablesExportError(f"refusing symlink or reparse point for {label}: {path!r}")
    if not check_ancestors:
        return
    anchored = path if path.is_absolute() else Path(os.path.normpath(os.path.join(os.getcwd(), str(path))))
    cur = anchored.parent
    seen: set[Path] = set()
    while cur not in seen:
        seen.add(cur)
        if _is_reparse_or_junction(cur):
            raise DataTablesExportError(f"refusing symlink or reparse ancestor for {label}: {cur!r}")
        parent = cur.parent
        if parent == cur:
            break
        cur = parent


def _write_staged_files(out_dir: Path, serialized: List[Tuple[str, bytes, int]]) -> None:
    """Atomically stage all payloads in `out_dir` (O_EXCL|O_NOFOLLOW|O_BINARY + fsync) then replace."""
    _reject_symlink_or_junction(out_dir, "data_out")
    created_dir = not out_dir.exists()
    try:
        out_dir.mkdir(parents=True, exist_ok=True)
        _reject_symlink_or_junction(out_dir, "data_out")
    except DataTablesExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise DataTablesExportError(f"failed creating output directory {out_dir!r}: {exc}") from exc

    open_flags = (
        os.O_WRONLY
        | os.O_CREAT
        | os.O_EXCL
        | getattr(os, "O_BINARY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )
    token = secrets.token_hex(8)
    created_tmps: List[Path] = []
    staged: List[Tuple[Path, Path]] = []
    replaced_finals: List[Path] = []

    def _cleanup() -> None:
        for tp in created_tmps:
            try:
                if tp.exists():
                    tp.unlink()
            except OSError:
                pass
        if created_dir:
            for fp in replaced_finals:
                try:
                    if fp.exists():
                        fp.unlink()
                except OSError:
                    pass
            try:
                out_dir.rmdir()
            except OSError:
                pass

    try:
        for fname, raw, _count in serialized:
            final_path = out_dir / fname
            _reject_symlink_or_junction(final_path, fname, check_ancestors=False)
            tmp_path = out_dir / f".{fname}.{os.getpid()}.{token}.tmp"
            fd = os.open(str(tmp_path), open_flags, 0o644)
            created_tmps.append(tmp_path)
            try:
                view = memoryview(raw)
                written = 0
                while written < len(view):
                    n = os.write(fd, view[written:])
                    if n <= 0:
                        raise OSError(f"short write to {tmp_path!r}")
                    written += n
                os.fsync(fd)
            finally:
                os.close(fd)
            staged.append((tmp_path, final_path))

        for tmp_path, final_path in staged:
            _reject_symlink_or_junction(final_path, final_path.name, check_ancestors=False)
            os.replace(str(tmp_path), str(final_path))
            replaced_finals.append(final_path)
    except DataTablesExportError:
        _cleanup()
        raise
    except (OSError, ValueError, TypeError) as exc:
        _cleanup()
        raise DataTablesExportError(f"failed writing staged outputs in {out_dir!r}: {exc}") from exc


def _parse_ini_safe(text: str, label: str) -> List[ini_reader.IniBlock]:
    if not isinstance(text, str):
        raise DataTablesExportError(f"{label}: expected INI text str")
    try:
        return ini_reader.parse_ini(text)
    except (ini_reader.IniParseError, ValueError, TypeError, OverflowError) as exc:
        raise DataTablesExportError(f"{label}: INI parse error: {exc}") from exc


def _field_values(blk: ini_reader.IniBlock, name: str) -> Optional[List[str]]:
    target = name.lower()
    matches = [k for k in blk.fields if k.lower() == target]
    if len(matches) > 1:
        raise DataTablesExportError(
            f"ambiguous case-variant duplicate field {name!r} in {blk.type} {blk.name!r}: {matches}"
        )
    if not matches:
        return None
    return blk.fields[matches[0]]


def _field_last(blk: ini_reader.IniBlock, name: str) -> Optional[str]:
    vals = _field_values(blk, name)
    return vals[-1] if vals else None


def _field_optional_nonempty(blk: ini_reader.IniBlock, name: str, default: str, ctx: str) -> str:
    raw = _field_last(blk, name)
    if raw is None:
        return default
    if not raw.strip():
        raise DataTablesExportError(f"{ctx}: explicit empty value for field {name}")
    return raw


def _parse_int(raw: Optional[str], field: str, ctx: str, *, min_val: Optional[int] = None) -> int:
    if raw is None:
        raise DataTablesExportError(f"{ctx}: missing integer field {field}")
    s = raw.strip()
    if not _ASCII_INT_RE.fullmatch(s):
        raise DataTablesExportError(f"{ctx}: invalid integer {raw!r} for {field}")
    val = int(s)
    if min_val is not None and val < min_val:
        raise DataTablesExportError(f"{ctx}: {field}={val} must be >= {min_val}")
    return val


def _parse_decimal_str(raw: Optional[str], field: str, ctx: str, *, min_val: Optional[Decimal] = None, positive: bool = False) -> str:
    if raw is None:
        raise DataTablesExportError(f"{ctx}: missing decimal field {field}")
    s = raw.strip()
    if not _ASCII_DEC_RE.fullmatch(s):
        raise DataTablesExportError(f"{ctx}: invalid decimal {raw!r} for {field}")
    try:
        val = ini_reader.parse_decimal(s)
    except (ini_reader.IniParseError, InvalidOperation, ValueError, OverflowError) as exc:
        raise DataTablesExportError(f"{ctx}: invalid decimal {raw!r} for {field}: {exc}") from exc
    if not val.is_finite():
        raise DataTablesExportError(f"{ctx}: non-finite decimal {raw!r} for {field}")
    if positive and val <= 0:
        raise DataTablesExportError(f"{ctx}: {field}={val} must be > 0")
    if min_val is not None and val < min_val:
        raise DataTablesExportError(f"{ctx}: {field}={val} must be >= {min_val}")
    return _format_canonical_decimal(val)


def _format_canonical_decimal(val: Decimal) -> str:
    if not val.is_finite():
        raise DataTablesExportError(f"non-finite Decimal {val!r}")
    if val == 0:
        return "0"
    with localcontext() as ctx:
        ctx.prec = 50
        norm = format(val.normalize(), "f")
    if "." in norm:
        norm = norm.rstrip("0").rstrip(".")
    return "0" if norm in ("", "-0") else norm


def _parse_bool(raw: Optional[str], field: str, ctx: str) -> bool:
    if raw is None:
        raise DataTablesExportError(f"{ctx}: missing bool field {field}")
    s = raw.strip().lower()
    if s in ("yes", "true", "1"):
        return True
    if s in ("no", "false", "0"):
        return False
    raise DataTablesExportError(f"{ctx}: invalid bool {raw!r} for {field}")


def _parse_ms_ticks(raw: Optional[str], field: str, ctx: str) -> int:
    ms = _parse_int(raw, field, ctx)
    if ms < 0:
        raise DataTablesExportError(f"{ctx}: negative duration {ms} for {field}")
    if ms == 0:
        return 0
    try:
        with localcontext() as dctx:
            dctx.prec = 50
            return ini_reader.parse_duration_ms_ceil_ticks(str(ms))
    except (ini_reader.IniParseError, ValueError, OverflowError) as exc:
        raise DataTablesExportError(f"{ctx}: invalid duration {raw!r} for {field}: {exc}") from exc


def _parse_rgb(raw: Optional[str], ctx: str) -> List[int]:
    if raw is None:
        raise DataTablesExportError(f"{ctx}: missing RGBColor")
    vals: Dict[str, int] = {}
    for tok in raw.split():
        if ":" not in tok:
            raise DataTablesExportError(f"{ctx}: malformed RGB token {tok!r}")
        k, v = tok.split(":", 1)
        ch = k.strip().upper()
        if ch not in ("R", "G", "B", "A") or ch in vals:
            raise DataTablesExportError(f"{ctx}: invalid/duplicate RGB channel {tok!r}")
        n = _parse_int(v, ch, ctx)
        if not (0 <= n <= 255):
            raise DataTablesExportError(f"{ctx}: RGB channel {ch}={n} out of [0, 255]")
        vals[ch] = n
    if not all(c in vals for c in ("R", "G", "B")):
        raise DataTablesExportError(f"{ctx}: incomplete RGB color {raw!r}")
    return [vals["R"], vals["G"], vals["B"], vals["A"]] if "A" in vals else [vals["R"], vals["G"], vals["B"]]


def _parse_xy_pair(raw: Optional[str], field: str, ctx: str) -> List[str]:
    if raw is None:
        raise DataTablesExportError(f"{ctx}: missing XY pair {field}")
    vals: Dict[str, str] = {}
    for tok in raw.split():
        if ":" not in tok:
            raise DataTablesExportError(f"{ctx}: malformed XY token {tok!r} for {field}")
        k, v = tok.split(":", 1)
        axis = k.strip().upper()
        if axis not in ("X", "Y") or axis in vals:
            raise DataTablesExportError(f"{ctx}: invalid/duplicate axis {tok!r} for {field}")
        vals[axis] = _parse_decimal_str(v, f"{field}.{axis}", ctx)
    if "X" not in vals or "Y" not in vals:
        raise DataTablesExportError(f"{ctx}: incomplete XY pair {raw!r} for {field}")
    return [vals["X"], vals["Y"]]


def _parse_xyz_triple(raw: Optional[str], field: str, ctx: str) -> List[str]:
    if raw is None:
        raise DataTablesExportError(f"{ctx}: missing XYZ triple {field}")
    vals: Dict[str, str] = {}
    for tok in raw.split():
        if ":" not in tok:
            raise DataTablesExportError(f"{ctx}: malformed XYZ token {tok!r} for {field}")
        k, v = tok.split(":", 1)
        axis = k.strip().upper()
        if axis not in ("X", "Y", "Z") or axis in vals:
            raise DataTablesExportError(f"{ctx}: invalid/duplicate axis {tok!r} for {field}")
        vals[axis] = _parse_decimal_str(v, f"{field}.{axis}", ctx)
    if not all(a in vals for a in ("X", "Y", "Z")):
        raise DataTablesExportError(f"{ctx}: incomplete XYZ triple {raw!r} for {field}")
    return [vals["X"], vals["Y"], vals["Z"]]


def _validate_safe_rel_path(raw: str, ctx: str) -> List[str]:
    if not isinstance(raw, str):
        raise DataTablesExportError(f"{ctx}: expected string path, got {raw!r}")
    s = raw.strip()
    if not s or "\x00" in s or ":" in s:
        raise DataTablesExportError(f"{ctx}: unsafe or empty path {raw!r}")
    cleaned = s.replace("\\", "/")
    if cleaned.startswith("/"):
        raise DataTablesExportError(f"{ctx}: absolute path rejected {raw!r}")
    parts = cleaned.split("/")
    for seg in parts:
        if not seg or seg in (".", ".."):
            raise DataTablesExportError(f"{ctx}: invalid path segment {seg!r} in {raw!r}")
    return parts


def _texture_to_png_name(tex_name: str, ctx: str) -> str:
    parts = _validate_safe_rel_path(tex_name, ctx)
    base = parts[-1]
    if base.lower().endswith(".tga"):
        stem = _validate_ascii_stem(base[:-4], ctx)
        return f"{stem}.png"
    if base.lower().endswith(".png"):
        stem = _validate_ascii_stem(base[:-4], ctx)
        return f"{stem}.png"
    raise DataTablesExportError(f"{ctx}: expected .tga/.png texture name, got {tex_name!r}")


def _fields_to_json(blk: ini_reader.IniBlock) -> Dict[str, Any]:
    _check_unique_lower_fields(blk, f"{blk.type} {blk.name!r}")
    out: Dict[str, Any] = {}
    for k in sorted(blk.fields):
        vals = blk.fields[k]
        out[k] = vals[0] if len(vals) == 1 else list(vals)
    return out


def _scan_trademarks_in_obj(obj: object, table_name: str, *, strict_values: bool = False) -> None:
    """Recursively scan all dict keys and string values for forbidden trademarks."""
    stack: List[Tuple[str, object]] = [(table_name, obj)]
    while stack:
        path, cur = stack.pop()
        if isinstance(cur, str):
            rx = FORBIDDEN_VALUE_TRADEMARK_RE if strict_values else FORBIDDEN_TRADEMARK_RE
            m = rx.search(cur)
            if m:
                raise DataTablesExportError(
                    f"forbidden trademark {m.group(0)!r} found at {path}"
                )
        elif isinstance(cur, Mapping):
            for k, v in cur.items():
                if isinstance(k, str):
                    mk = FORBIDDEN_TRADEMARK_RE.search(k)
                    if mk:
                        raise DataTablesExportError(
                            f"forbidden trademark {mk.group(0)!r} found in key {k!r} at {path}"
                        )
                stack.append((f"{path}.{k}", v))
        elif isinstance(cur, (list, tuple)):
            for idx, item in enumerate(cur):
                stack.append((f"{path}[{idx}]", item))


# ---------------------------------------------------------------------------
# W3D weapon-mount extraction (turret / pitch / muzzle pivots)
# ---------------------------------------------------------------------------

def _quat_mul(
    a: Tuple[float, float, float, float],
    b: Tuple[float, float, float, float],
) -> Tuple[float, float, float, float]:
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    rx = aw * bx + ax * bw + ay * bz - az * by
    ry = aw * by - ax * bz + ay * bw + az * bx
    rz = aw * bz + ax * by - ay * bx + az * bw
    rw = aw * bw - ax * bx - ay * by - az * bz
    mag = math.sqrt(rx * rx + ry * ry + rz * rz + rw * rw)
    if not math.isfinite(mag) or mag < 1e-12:
        raise DataTablesExportError("degenerate or non-finite quaternion product in W3D hierarchy")
    return (rx / mag, ry / mag, rz / mag, rw / mag)


def _quat_rotate_vec(
    q: Tuple[float, float, float, float],
    v: Tuple[float, float, float],
) -> Tuple[float, float, float]:
    qx, qy, qz, qw = q
    mag = math.sqrt(qx * qx + qy * qy + qz * qz + qw * qw)
    if not math.isfinite(mag) or mag < 1e-12:
        raise DataTablesExportError("degenerate or non-finite quaternion in W3D pivot")
    qx, qy, qz, qw = qx / mag, qy / mag, qz / mag, qw / mag
    vx, vy, vz = v
    tx = 2.0 * (qy * vz - qz * vy)
    ty = 2.0 * (qz * vx - qx * vz)
    tz = 2.0 * (qx * vy - qy * vx)
    return (
        vx + qw * tx + (qy * tz - qz * ty),
        vy + qw * ty + (qz * tx - qx * tz),
        vz + qw * tz + (qx * ty - qy * tx),
    )


def _clean_coord(v: float) -> str:
    if not math.isfinite(v):
        raise DataTablesExportError(f"non-finite pivot coordinate {v!r}")
    r = round(v, 6)
    if r == 0.0:
        return "0"
    return _format_canonical_decimal(Decimal(f"{r:.6f}"))


def extract_weapon_mounts_from_w3d_dir(
    w3d_dir: Path,
    model_names: Collection[str],
) -> Dict[str, Dict[str, object]]:
    """Extract turret/pitch/muzzle pivot metadata from W3D files for ``model_names``."""
    if (
        not isinstance(model_names, Collection)
        or isinstance(model_names, (str, bytes, bytearray, Mapping))
    ):
        raise DataTablesExportError("model_names must be a collection of model name strings")
    try:
        root = Path(w3d_dir)
        _reject_symlink_or_junction(root, "w3d_dir")
        if not root.is_dir():
            raise DataTablesExportError(f"W3D directory does not exist: {root}")
        root_resolved = root.resolve()
        # Case-folded index rejecting symlinks, junctions, and path escapes.
        w3d_index: Dict[str, Path] = {}
        for entry in sorted(root.iterdir(), key=lambda p: (p.name.lower(), p.name)):
            if entry.suffix.lower() != ".w3d":
                continue
            _reject_symlink_or_junction(entry, f"W3D file {entry.name}", check_ancestors=False)
            if not entry.is_file():
                continue
            try:
                entry.resolve().relative_to(root_resolved)
            except ValueError as exc:
                raise DataTablesExportError(f"W3D file escapes directory: {entry}") from exc
            key = _validate_ascii_stem(entry.stem, "w3d model")
            if key in w3d_index:
                raise DataTablesExportError(
                    f"case-folded W3D collision: {w3d_index[key].name!r} vs {entry.name!r}"
                )
            w3d_index[key] = entry
    except DataTablesExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise DataTablesExportError(f"failed scanning W3D directory {w3d_dir!r}: {exc}") from exc

    unique_names: List[str] = []
    seen_req: Dict[str, str] = {}
    for raw_name in model_names:
        if not isinstance(raw_name, str) or not raw_name.strip():
            raise DataTablesExportError(f"invalid model name {raw_name!r}")
        stem_req = _validate_ascii_stem(raw_name, "model")
        prev = seen_req.get(stem_req)
        if prev is None:
            seen_req[stem_req] = raw_name
            unique_names.append(raw_name)
        elif prev != raw_name:
            raise DataTablesExportError(
                f"ambiguous case-variant model names: {prev!r} vs {raw_name!r}"
            )
    unique_names.sort()

    mounts: Dict[str, Dict[str, object]] = {}
    for mname in unique_names:
        stem = _validate_ascii_stem(mname, "model")
        w3d_path = w3d_index.get(stem)
        if w3d_path is None:
            raise DataTablesExportError(f"missing W3D model file for {mname!r} in {root}")
        try:
            wf = read_w3d_file(w3d_path)
        except (W3dReadError, OSError, ValueError, TypeError) as exc:
            raise DataTablesExportError(f"failed reading W3D model {w3d_path}: {exc}") from exc

        turret_pivot: Optional[str] = None
        pitch_pivot: Optional[str] = None
        muzzle_pivots: List[Dict[str, object]] = []
        seen_muzzle_upper: set[str] = set()

        if wf.hierarchy is not None:
            pivots = wf.hierarchy.pivots
            world_pos: List[Tuple[float, float, float]] = []
            world_rot: List[Tuple[float, float, float, float]] = []
            for idx, piv in enumerate(pivots):
                if piv.parent_idx == 0xFFFFFFFF:
                    wp = piv.translation
                    wq = piv.rotation
                else:
                    if piv.parent_idx >= idx:
                        raise DataTablesExportError(
                            f"W3D {mname}: invalid parent_idx {piv.parent_idx} at pivot {idx}"
                        )
                    pp = world_pos[piv.parent_idx]
                    pq = world_rot[piv.parent_idx]
                    rt = _quat_rotate_vec(pq, piv.translation)
                    wp = (pp[0] + rt[0], pp[1] + rt[1], pp[2] + rt[2])
                    wq = _quat_mul(pq, piv.rotation)
                world_pos.append(wp)
                world_rot.append(wq)

                upper_name = piv.name.upper()
                if upper_name == "TURRET":
                    if turret_pivot is not None:
                        raise DataTablesExportError(f"W3D {mname}: duplicate TURRET pivot {piv.name!r}")
                    turret_pivot = piv.name
                elif upper_name == "PITCH":
                    if pitch_pivot is not None:
                        raise DataTablesExportError(f"W3D {mname}: duplicate PITCH pivot {piv.name!r}")
                    pitch_pivot = piv.name
                elif upper_name.startswith("MUZZLEFX"):
                    if upper_name in seen_muzzle_upper:
                        raise DataTablesExportError(f"W3D {mname}: duplicate muzzle pivot {piv.name!r}")
                    seen_muzzle_upper.add(upper_name)
                    x, y, z = wp
                    muzzle_pivots.append(
                        {
                            "name": piv.name,
                            "offset_godot": [_clean_coord(x), _clean_coord(z), _clean_coord(-y)],
                            "offset_sage": [_clean_coord(x), _clean_coord(y), _clean_coord(z)],
                        }
                    )

        muzzle_pivots.sort(key=lambda item: str(item["name"]))
        mounts[mname] = {
            "barrel_count": len(muzzle_pivots),
            "has_turret": turret_pivot is not None,
            "muzzle_pivots": muzzle_pivots,
            "pitch_pivot": pitch_pivot,
            "turret_pivot": turret_pivot,
        }

    return mounts


# ---------------------------------------------------------------------------
# Credits ordered line extraction (preserves Style/Text/Blank interleaving)
# ---------------------------------------------------------------------------

def _parse_credits_ordered(ini_text: str) -> Dict[str, object]:
    if not isinstance(ini_text, str):
        raise DataTablesExportError("Data/INI/Credits.ini: expected INI text str")
    parsed_blocks = _parse_ini_safe(ini_text, "Data/INI/Credits.ini")
    credits_blocks = ini_reader.blocks_of_type(parsed_blocks, "Credits")
    if len(credits_blocks) != 1 or len(parsed_blocks) != 1:
        raise DataTablesExportError(
            f"Credits.ini: expected exactly 1 Credits block, got {len(credits_blocks)} (total={len(parsed_blocks)})"
        )
    _check_unique_lower_fields(credits_blocks[0], "Credits.ini")

    lines_out: List[Dict[str, str]] = []
    in_credits = False
    closed = False
    current_style = "NORMAL"
    scroll_rate = 1
    scroll_every = 1
    scroll_down = False
    colors: Dict[str, List[int]] = {}

    for raw_line in ini_text.splitlines():
        line = ini_reader.strip_inline_comment(raw_line).strip()
        if not line:
            continue
        if closed:
            raise DataTablesExportError(f"Credits.ini: unexpected trailing content after End: {line!r}")
        if not in_credits:
            if line.lower() == "credits":
                in_credits = True
                continue
            raise DataTablesExportError(f"Credits.ini: unexpected content before Credits block: {line!r}")
        if line.lower() == "end":
            closed = True
            continue
        if line.lower() == "blank":
            lines_out.append({"style": "BLANK", "text": ""})
            continue
        if "=" not in line:
            raise DataTablesExportError(f"Credits.ini: unexpected bare line {line!r}")
        key, val = (part.strip() for part in line.split("=", 1))
        kl = key.lower()
        if kl not in _CREDITS_KEYS:
            raise DataTablesExportError(f"Credits.ini: unknown key {key!r}")
        if kl == "scrollrate":
            scroll_rate = _parse_int(val, "ScrollRate", "Credits", min_val=0)
        elif kl == "scrollrateeveryframes":
            scroll_every = _parse_int(val, "ScrollRateEveryFrames", "Credits", min_val=1)
        elif kl == "scrolldown":
            scroll_down = _parse_bool(val, "ScrollDown", "Credits")
        elif kl == "titlecolor":
            colors["title"] = _parse_rgb(val, "Credits.TitleColor")
        elif kl == "minortitlecolor":
            colors["minor_title"] = _parse_rgb(val, "Credits.MinorTitleColor")
        elif kl == "normalcolor":
            colors["normal"] = _parse_rgb(val, "Credits.NormalColor")
        elif kl == "style":
            style_up = val.upper()
            if style_up not in _CREDITS_STYLES:
                raise DataTablesExportError(f"Credits.ini: unknown Style {val!r}")
            current_style = style_up
        elif kl == "text":
            if val.startswith('"') or val.endswith('"'):
                if len(val) < 2 or not (val.startswith('"') and val.endswith('"')):
                    raise DataTablesExportError(f"Credits.ini: unbalanced quotes in Text {val!r}")
                inner = val[1:-1]
                if '"' in inner:
                    raise DataTablesExportError(f"Credits.ini: unexpected internal quote in Text {val!r}")
                val = inner
            lines_out.append({"style": current_style, "text": val})

    if not in_credits or not closed or not lines_out:
        raise DataTablesExportError("Credits.ini: missing, unclosed, or empty Credits block")
    return {
        "colors": dict(sorted(colors.items())),
        "lines": lines_out,
        "scroll_down": scroll_down,
        "scroll_rate": scroll_rate,
        "scroll_rate_every_frames": scroll_every,
    }


# ---------------------------------------------------------------------------
# Main table builder
# ---------------------------------------------------------------------------

def _default_ini_files() -> Dict[str, str]:
    merged: Dict[str, str] = {}
    for src_fn in (
        gen_ini_core.get_core_ini_files,
        gen_ini_combat.get_combat_ini_files,
        gen_ini_objects.get_object_ini_files,
    ):
        part = src_fn()
        for k, v in part.items():
            if k in merged:
                raise DataTablesExportError(f"duplicate INI generator key {k!r}")
            merged[k] = v
    return merged


def _build_input_defaults(mouse_blk: ini_reader.IniBlock) -> Dict[str, object]:
    ctrl = PORT_DEFINED["controls"]
    actions: Dict[str, List[Dict[str, str]]] = {}
    for action_name, bindings in sorted(ctrl["default_keymap_actions"].items()):
        actions[action_name] = [
            {"key": str(b["key"]), "mods": str(b["mods"])} for b in bindings
        ]
    # Control groups 0..9
    for n in range(10):
        actions[f"group_{n}_select"] = [{"key": str(n), "mods": ""}]
        actions[f"group_{n}_assign"] = [{"key": str(n), "mods": "CTRL"}]
        actions[f"group_{n}_add"] = [{"key": str(n), "mods": "SHIFT"}]
    # Camera bookmarks 1..4 (F5..F8)
    for b in range(1, 5):
        fk = f"F{b + 4}"
        actions[f"bookmark_{b}_recall"] = [{"key": fk, "mods": ""}]
        actions[f"bookmark_{b}_save"] = [{"key": fk, "mods": "SHIFT"}]

    return {
        "actions": dict(sorted(actions.items())),
        "default_use_alternate_mouse": bool(ctrl["default_use_alternate_mouse"]),
        "double_click_ms": int(ctrl["double_click_ms"]),
        "drag_tolerance_3d": _parse_int(_field_last(mouse_blk, "DragTolerance3D"), "DragTolerance3D", "Mouse"),
        "drag_tolerance_ms": _parse_int(_field_last(mouse_blk, "DragToleranceMS"), "DragToleranceMS", "Mouse"),
        "drag_tolerance_px": _parse_int(_field_last(mouse_blk, "DragTolerance"), "DragTolerance", "Mouse"),
        "prefer_selection_modifier": str(ctrl["prefer_selection_modifier"]),
        "right_mouse_scroll_with_alternate_mouse": bool(ctrl["right_mouse_scroll_with_alternate_mouse"]),
        "schema_version": DATA_SCHEMA_VERSION,
    }


def _extract_map_id(map_path_str: str, ctx: str) -> str:
    parts = _validate_safe_rel_path(map_path_str, ctx)
    last = parts[-1]
    if not last.lower().endswith(".map"):
        raise DataTablesExportError(f"{ctx}: expected .map path, got {map_path_str!r}")
    stem = last[:-4]
    if not _MAP_ID_RE.fullmatch(stem) or stem.lower() in RESERVED_DEVICE_STEMS:
        raise DataTablesExportError(f"{ctx}: invalid or reserved map id {stem!r} from {map_path_str!r}")
    return stem


def _canonical_mods(mods: str) -> str:
    tokens = [tok.strip().upper() for tok in mods.split("+") if tok.strip()]
    return "+".join(sorted(set(tokens)))


def _check_unique_lower_fields(blk: ini_reader.IniBlock, ctx: str) -> None:
    seen: Dict[str, str] = {}
    for k in blk.fields:
        kl = k.lower()
        if kl in seen:
            raise DataTablesExportError(
                f"{ctx}: ambiguous case-variant duplicate field {seen[kl]!r} vs {k!r}"
            )
        seen[kl] = k


def _camel_to_snake(name: str) -> str:
    s1 = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
    return re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", s1).lower()


def build_all_data_tables(
    *,
    w3d_dir: Optional[Path] = None,
    ini_files: Optional[Mapping[str, str]] = None,
    strings_map: Optional[Mapping[str, str]] = None,
) -> Dict[str, Dict[str, object]]:
    """Build and strictly cross-validate all 15 canonical Godot `.data` tables."""
    try:
        if ini_files is None:
            texts: Mapping[str, str] = _default_ini_files()
        else:
            if not isinstance(ini_files, Mapping):
                raise DataTablesExportError("ini_files must be a mapping of path -> INI text")
            texts = ini_files

        def parse_file(key: str) -> List[ini_reader.IniBlock]:
            if key not in texts:
                raise DataTablesExportError(f"missing required INI file {key!r}")
            return _parse_ini_safe(texts[key], key)

        # --- Weapons (35) ---
        weapon_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Weapon.ini"), "Weapon")
        weapons: Dict[str, Dict[str, object]] = {}
        seen_wep_lower: set[str] = set()
        for wb in weapon_blocks:
            wname = wb.name.strip()
            if not wname or wname.lower() in seen_wep_lower:
                raise DataTablesExportError(f"Weapon.ini: empty or duplicate weapon {wname!r}")
            seen_wep_lower.add(wname.lower())
            proj_obj_raw = _field_last(wb, "ProjectileObject")
            if proj_obj_raw is not None and not proj_obj_raw.strip():
                raise DataTablesExportError(f"Weapon {wname}: explicit empty ProjectileObject")
            proj_obj = proj_obj_raw.strip() if proj_obj_raw is not None else None
            clip_size = _parse_int(_field_optional_nonempty(wb, "ClipSize", "0", f"Weapon {wname}"), "ClipSize", f"Weapon {wname}", min_val=0)
            reload_ms = _parse_int(_field_optional_nonempty(wb, "ClipReloadTime", "0", f"Weapon {wname}"), "ClipReloadTime", f"Weapon {wname}", min_val=0)
            delay_ms = _parse_int(_field_last(wb, "DelayBetweenShots"), "DelayBetweenShots", f"Weapon {wname}", min_val=1)
            attack_range_str = _parse_decimal_str(_field_last(wb, "AttackRange"), "AttackRange", f"Weapon {wname}", min_val=Decimal(0))
            min_range_raw = _field_last(wb, "MinimumAttackRange")
            min_range_str = _parse_decimal_str(min_range_raw if min_range_raw is not None else "0", "MinimumAttackRange", f"Weapon {wname}", min_val=Decimal(0))
            if Decimal(min_range_str) > Decimal(attack_range_str):
                raise DataTablesExportError(
                    f"Weapon {wname}: MinimumAttackRange {min_range_str} > AttackRange {attack_range_str}"
                )
            weapons[wname] = {
                "anti_airborne_infantry": _parse_bool(_field_optional_nonempty(wb, "AntiAirborneInfantry", "No", f"Weapon {wname}"), "AntiAirborneInfantry", f"Weapon {wname}"),
                "anti_airborne_vehicle": _parse_bool(_field_optional_nonempty(wb, "AntiAirborneVehicle", "No", f"Weapon {wname}"), "AntiAirborneVehicle", f"Weapon {wname}"),
                "anti_ground": _parse_bool(_field_optional_nonempty(wb, "AntiGround", "No", f"Weapon {wname}"), "AntiGround", f"Weapon {wname}"),
                "attack_range": attack_range_str,
                "clip_reload_ms": reload_ms,
                "clip_reload_ticks": _parse_ms_ticks(str(reload_ms), "ClipReloadTime", f"Weapon {wname}"),
                "clip_size": clip_size,
                "damage": _parse_decimal_str(_field_last(wb, "PrimaryDamage"), "PrimaryDamage", f"Weapon {wname}", min_val=Decimal(0)),
                "damage_radius": _parse_decimal_str(_field_last(wb, "PrimaryDamageRadius"), "PrimaryDamageRadius", f"Weapon {wname}", min_val=Decimal(0)),
                "damage_type": (_field_last(wb, "DamageType") or "").strip(),
                "death_type": (_field_last(wb, "DeathType") or "").strip(),
                "delay_ms": delay_ms,
                "delay_ticks": _parse_ms_ticks(str(delay_ms), "DelayBetweenShots", f"Weapon {wname}"),
                "detonation_fx": (_field_last(wb, "ProjectileDetonationFX") or None),
                "fire_fx": (_field_last(wb, "FireFX") or None),
                "fire_sound": (_field_last(wb, "FireSound") or None),
                "hitscan": proj_obj is None,
                "min_range": min_range_str,
                "name": wname,
                "projectile_object": proj_obj,
                "radius_damage_affects": (_field_last(wb, "RadiusDamageAffects") or "").split(),
                "weapon_speed": _parse_decimal_str(_field_last(wb, "WeaponSpeed"), "WeaponSpeed", f"Weapon {wname}", min_val=Decimal(0)),
            }

        # --- Armor (10 sets x 9 damage types) ---
        armor_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Armor.ini"), "Armor")
        raw_armors: Dict[str, Dict[str, str]] = {}
        seen_armor_lower: set[str] = set()
        all_dtypes: set[str] = set()
        for ab in armor_blocks:
            aname = ab.name.strip()
            if not aname or aname.lower() in seen_armor_lower:
                raise DataTablesExportError(f"Armor.ini: empty or duplicate armor {aname!r}")
            seen_armor_lower.add(aname.lower())
            mults: Dict[str, str] = {}
            seen_dt_lower: set[str] = set()
            for entry in (_field_values(ab, "Armor") or []):
                parts = entry.split(None, 1)
                if len(parts) != 2:
                    raise DataTablesExportError(f"Armor {aname}: malformed line {entry!r}")
                dt, pct_raw = parts[0].strip(), parts[1].strip()
                if dt.lower() in seen_dt_lower:
                    raise DataTablesExportError(f"Armor {aname}: duplicate damage type {dt!r}")
                seen_dt_lower.add(dt.lower())
                if not _ASCII_PERCENT_RE.fullmatch(pct_raw):
                    raise DataTablesExportError(f"Armor {aname}: bad percent {pct_raw!r}")
                try:
                    with localcontext() as dctx:
                        dctx.prec = 50
                        dec = ini_reader.parse_percent(pct_raw)
                except (ini_reader.IniParseError, InvalidOperation, ValueError) as exc:
                    raise DataTablesExportError(f"Armor {aname}: bad percent {pct_raw!r}: {exc}") from exc
                if not dec.is_finite() or dec < 0:
                    raise DataTablesExportError(f"Armor {aname}: invalid multiplier {dec} for {dt}")
                mults[dt] = _format_canonical_decimal(dec)
                all_dtypes.add(dt)
            if "DEFAULT" not in mults:
                raise DataTablesExportError(f"Armor {aname}: missing DEFAULT entry")
            raw_armors[aname] = mults
        damage_types_sorted = sorted(all_dtypes)
        armors_table = {
            "armors": {
                aname: {
                    "name": aname,
                    "raw_multipliers": dict(sorted(mults.items())),
                    "resolved_multipliers": {dt: mults.get(dt, mults["DEFAULT"]) for dt in damage_types_sorted},
                }
                for aname, mults in sorted(raw_armors.items())
            },
            "damage_types": damage_types_sorted,
            "schema_version": DATA_SCHEMA_VERSION,
        }

        # --- Locomotors (7) ---
        loco_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Locomotor.ini"), "Locomotor")
        locomotors: Dict[str, Dict[str, object]] = {}
        seen_loco_lower: set[str] = set()
        for lb in loco_blocks:
            lname = lb.name.strip()
            if not lname or lname.lower() in seen_loco_lower:
                raise DataTablesExportError(f"Locomotor.ini: empty or duplicate locomotor {lname!r}")
            seen_loco_lower.add(lname.lower())
            _check_unique_lower_fields(lb, f"Locomotor {lname}")
            lentry: Dict[str, object] = {"name": lname}
            for fk in sorted(lb.fields):
                fval = _field_last(lb, fk)
                fkl = fk.lower()
                snake = _camel_to_snake(fk)
                if snake in lentry:
                    raise DataTablesExportError(f"Locomotor {lname}: duplicate normalized field {snake!r} from {fk!r}")
                if fkl in _LOCO_BOOL_FIELDS_LOWER:
                    lentry[snake] = _parse_bool(fval, fk, f"Locomotor {lname}")
                elif fkl in _LOCO_LIST_FIELDS_LOWER:
                    lentry[snake] = (fval or "").split()
                elif fkl in _LOCO_STR_FIELDS_LOWER:
                    lentry[snake] = (fval or "").strip()
                else:
                    lentry[snake] = _parse_decimal_str(fval, fk, f"Locomotor {lname}", min_val=Decimal(0))
            locomotors[lname] = dict(sorted(lentry.items()))

        # --- OCLs (4) ---
        ocl_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/ObjectCreationList.ini"), "ObjectCreationList")
        ocls: Dict[str, Dict[str, object]] = {}
        seen_ocl_lower: set[str] = set()
        for ob in ocl_blocks:
            ocl_name = ob.name.strip()
            if not ocl_name or ocl_name.lower() in seen_ocl_lower:
                raise DataTablesExportError(f"ObjectCreationList.ini: empty or duplicate OCL {ocl_name!r}")
            seen_ocl_lower.add(ocl_name.lower())
            entries: List[Dict[str, object]] = []
            for ch in ob.children:
                e: Dict[str, object] = {
                    "count": _parse_int(_field_optional_nonempty(ch, "Count", "1", f"OCL {ocl_name}"), "Count", f"OCL {ocl_name}", min_val=1),
                    "disposition": (_field_last(ch, "Disposition") or "").split(),
                    "kind": ch.type,
                    "mass": _parse_decimal_str(_field_last(ch, "Mass"), "Mass", f"OCL {ocl_name}", positive=True) if _field_last(ch, "Mass") is not None else None,
                    "min_dist_a": _parse_decimal_str(_field_last(ch, "MinDistanceAFormation"), "MinDistanceAFormation", f"OCL {ocl_name}", min_val=Decimal(0)) if _field_last(ch, "MinDistanceAFormation") is not None else None,
                    "min_dist_b": _parse_decimal_str(_field_last(ch, "MinDistanceBFormation"), "MinDistanceBFormation", f"OCL {ocl_name}", min_val=Decimal(0)) if _field_last(ch, "MinDistanceBFormation") is not None else None,
                    "model_names": (_field_last(ch, "ModelNames") or "").split(),
                    "object_names": (_field_last(ch, "ObjectNames") or "").split(),
                    "spread_formation": _parse_bool(_field_optional_nonempty(ch, "SpreadFormation", "No", f"OCL {ocl_name}"), "SpreadFormation", f"OCL {ocl_name}"),
                }
                entries.append(e)
            ocls[ocl_name] = {"entries": entries, "name": ocl_name}

        # --- FX (12 FXLists, 19 ParticleSystems, DefaultDamageFX) ---
        ps_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/ParticleSystem.ini"), "ParticleSystem")
        particle_systems: Dict[str, Dict[str, object]] = {}
        seen_ps_lower: set[str] = set()
        for pb in ps_blocks:
            ps_name = pb.name.strip()
            if not ps_name or ps_name.lower() in seen_ps_lower:
                raise DataTablesExportError(f"ParticleSystem.ini: empty or duplicate {ps_name!r}")
            seen_ps_lower.add(ps_name.lower())
            tex_raw = _field_last(pb, "ParticleName")
            if not tex_raw:
                raise DataTablesExportError(f"ParticleSystem {ps_name}: missing ParticleName")
            particle_systems[ps_name] = {
                "fields": _fields_to_json(pb),
                "name": ps_name,
                "texture": _texture_to_png_name(tex_raw, f"ParticleSystem {ps_name}"),
            }

        fx_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/FXList.ini"), "FXList")
        fx_lists: Dict[str, Dict[str, object]] = {}
        seen_fx_lower: set[str] = set()
        for fb in fx_blocks:
            fx_name = fb.name.strip()
            if not fx_name or fx_name.lower() in seen_fx_lower:
                raise DataTablesExportError(f"FXList.ini: empty or duplicate {fx_name!r}")
            seen_fx_lower.add(fx_name.lower())
            ps_refs: List[str] = []
            snd_refs: List[str] = []
            view_shakes: List[str] = []
            for ch in fb.children:
                if ch.type == "ParticleSystem":
                    nm = (_field_last(ch, "Name") or "").strip()
                    if not nm:
                        raise DataTablesExportError(f"FXList {fx_name}: empty ParticleSystem Name")
                    ps_refs.append(nm)
                elif ch.type == "Sound":
                    nm = (_field_last(ch, "Name") or "").strip()
                    if not nm:
                        raise DataTablesExportError(f"FXList {fx_name}: empty Sound Name")
                    snd_refs.append(nm)
                elif ch.type == "ViewShake":
                    nm = (_field_last(ch, "Type") or "").strip()
                    if nm:
                        view_shakes.append(nm)
                else:
                    raise DataTablesExportError(f"FXList {fx_name}: unknown child block {ch.type!r}")
            fx_lists[fx_name] = {
                "name": fx_name,
                "particle_systems": ps_refs,
                "sounds": snd_refs,
                "view_shakes": view_shakes,
            }

        dfx_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/DamageFX.ini"), "DamageFX")
        if len(dfx_blocks) != 1:
            raise DataTablesExportError(f"DamageFX.ini: expected 1 block, got {len(dfx_blocks)}")
        dfx_b = dfx_blocks[0]

        def _parse_dfx_pairs(field: str, *, as_int: bool = False) -> Dict[str, object]:
            out: Dict[str, object] = {}
            seen_dk_lower: set[str] = set()
            for line in _field_values(dfx_b, field) or []:
                parts = line.split(None, 1)
                if len(parts) != 2:
                    raise DataTablesExportError(f"DamageFX.{field}: malformed entry {line!r}")
                dk = parts[0].strip()
                dv = parts[1].strip()
                if dk.lower() in seen_dk_lower:
                    raise DataTablesExportError(f"DamageFX.{field}: duplicate damage type {dk!r}")
                seen_dk_lower.add(dk.lower())
                out[dk] = _parse_int(dv, field, f"DamageFX.{dk}", min_val=0) if as_int else dv
            return dict(sorted(out.items()))

        damage_fx = {
            "amount_for_major_fx": _parse_dfx_pairs("AmountForMajorFX", as_int=True),
            "major_fx": _parse_dfx_pairs("MajorFX"),
            "minor_fx": _parse_dfx_pairs("MinorFX"),
            "name": dfx_b.name,
            "throttle_time_ms": _parse_dfx_pairs("ThrottleTime", as_int=True),
        }

        # --- SpecialPowers (11) ---
        sp_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/SpecialPower.ini"), "SpecialPower")
        powers_raw_for_val: Dict[str, Dict[str, object]] = {}
        powers: Dict[str, Dict[str, object]] = {}
        seen_sp_lower: set[str] = set()
        power_by_science: Dict[str, str] = {}
        for pb in sp_blocks:
            pname = pb.name.strip()
            if not pname or pname.lower() in seen_sp_lower:
                raise DataTablesExportError(f"SpecialPower.ini: empty or duplicate {pname!r}")
            seen_sp_lower.add(pname.lower())
            req_sci_raw = _field_last(pb, "RequiredScience")
            if req_sci_raw is not None and not req_sci_raw.strip():
                raise DataTablesExportError(f"SpecialPower {pname}: explicit empty RequiredScience")
            req_sci = req_sci_raw.strip() if req_sci_raw is not None else None
            reload_ms = _parse_int(_field_last(pb, "ReloadTime"), "ReloadTime", f"SpecialPower {pname}", min_val=0)
            radius_str = _parse_decimal_str(_field_last(pb, "RadiusCursorRadius"), "RadiusCursorRadius", f"SpecialPower {pname}", min_val=Decimal(0))
            powers_raw_for_val[pname] = {"radius": radius_str}
            if req_sci:
                if req_sci in power_by_science:
                    raise DataTablesExportError(f"two powers require same science {req_sci!r}")
                power_by_science[req_sci] = pname
            if pname not in POWER_EFFECT_PARAMS:
                raise DataTablesExportError(f"SpecialPower {pname!r} missing from POWER_EFFECT_PARAMS")
            powers[pname] = {
                "cameo": roster.POWER_MAP[pname].cameo if pname in roster.POWER_MAP else "Cam_SH_Star",
                "desc_key": f"SP:{pname}_DESC",
                "display_key": f"SP:{pname}",
                "enum": (_field_last(pb, "Enum") or "").strip(),
                "initiate_sound": (_field_last(pb, "InitiateSound") or None),
                "name": pname,
                "power_params": dict(POWER_EFFECT_PARAMS[pname]),
                "provider_building": None,
                "public_timer": _parse_bool(_field_optional_nonempty(pb, "PublicTimer", "No", f"SpecialPower {pname}"), "PublicTimer", f"SpecialPower {pname}"),
                "radius": radius_str,
                "reload_ms": reload_ms,
                "reload_ticks": _parse_ms_ticks(str(reload_ms), "ReloadTime", f"SpecialPower {pname}"),
                "required_science": req_sci,
                "shortcut": _parse_bool(_field_optional_nonempty(pb, "ShortcutPower", "No", f"SpecialPower {pname}"), "ShortcutPower", f"SpecialPower {pname}"),
            }
        pp_errors = validate_power_params(powers_raw_for_val)
        if pp_errors:
            raise DataTablesExportError(f"power_params validation failed: {pp_errors}")

        # --- Sciences (12; 9 grantable) ---
        sci_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Science.ini"), "Science")
        sciences: Dict[str, Dict[str, object]] = {}
        seen_sci_lower: set[str] = set()
        for sb in sci_blocks:
            sname = sb.name.strip()
            if not sname or sname.lower() in seen_sci_lower:
                raise DataTablesExportError(f"Science.ini: empty or duplicate {sname!r}")
            seen_sci_lower.add(sname.lower())
            mapped_power = power_by_science.get(sname)
            if sname in SCIENCE_CAMEO_BY_NAME:
                cameo = SCIENCE_CAMEO_BY_NAME[sname]
            elif mapped_power and mapped_power in roster.POWER_MAP:
                cameo = roster.POWER_MAP[mapped_power].cameo
            else:
                cameo = "Cam_SH_Star"
            sciences[sname] = {
                "cameo": cameo,
                "desc_key": (_field_last(sb, "Description") or "").strip(),
                "display_key": (_field_last(sb, "DisplayName") or "").strip(),
                "faction_side": None,
                "is_grantable": _parse_bool(_field_last(sb, "IsGrantable"), "IsGrantable", f"Science {sname}"),
                "mapped_power": mapped_power,
                "name": sname,
                "passive_effect": dict(PASSIVE_SCIENCE_EFFECTS[sname]) if sname in PASSIVE_SCIENCE_EFFECTS else None,
                "point_cost": _parse_int(_field_last(sb, "SciencePurchasePointCost"), "SciencePurchasePointCost", f"Science {sname}", min_val=0),
                "prereq_sciences": (_field_last(sb, "PrerequisiteSciences") or "").split(),
            }

        # --- Objects (92 = DefaultThingTemplate + 91 spawnable) ---
        obj_keys = (
            "Data/INI/Default/Object.ini",
            "Data/INI/Object/Coalition.ini",
            "Data/INI/Object/Syndicate.ini",
            "Data/INI/Object/Insurgents.ini",
            "Data/INI/Object/World.ini",
        )
        raw_obj_blocks: List[ini_reader.IniBlock] = []
        for ok in obj_keys:
            raw_obj_blocks.extend(ini_reader.blocks_of_type(parse_file(ok), "Object"))

        # Collect model names for W3D pivot weapon-mount extraction
        spawnable_model_names: List[str] = []
        for ob in raw_obj_blocks:
            if ob.name == "DefaultThingTemplate":
                continue
            draw_blk = next((m for m in ob.children_of("Draw")), None)
            if draw_blk is not None:
                dcs = draw_blk.child("DefaultConditionState")
                if dcs is not None and _field_last(dcs, "Model"):
                    spawnable_model_names.append(str(_field_last(dcs, "Model")).strip())

        if w3d_dir is None:
            with tempfile.TemporaryDirectory(prefix="lc_dt_w3d_") as td:
                gen_models.generate_all(Path(td))
                weapon_mounts = extract_weapon_mounts_from_w3d_dir(
                    Path(td) / "Art" / "W3D", spawnable_model_names
                )
        else:
            weapon_mounts = extract_weapon_mounts_from_w3d_dir(w3d_dir, spawnable_model_names)

        # Build legacy CommandButtons & CommandSets first so overlay can apply object overrides.
        btn_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/CommandButton.ini"), "CommandButton")
        legacy_buttons: Dict[str, Dict[str, object]] = {}
        seen_btn_lower: set[str] = set()
        for bb in btn_blocks:
            bname = bb.name.strip()
            if not bname or bname.lower() in seen_btn_lower:
                raise DataTablesExportError(f"CommandButton.ini: empty or duplicate {bname!r}")
            seen_btn_lower.add(bname.lower())
            legacy_buttons[bname] = {
                "border_type": _field_last(bb, "ButtonBorderType"),
                "command": _field_last(bb, "Command"),
                "desc_label_key": _field_last(bb, "DescriptLabel"),
                "image": _field_last(bb, "ButtonImage"),
                "name": bname,
                "options": (_field_last(bb, "Options") or "").split(),
                "target_object": _field_last(bb, "Object"),
                "target_science": _field_last(bb, "Science"),
                "target_special_power": _field_last(bb, "SpecialPower"),
                "target_upgrade": _field_last(bb, "Upgrade"),
                "text_label_key": _field_last(bb, "TextLabel"),
            }

        cset_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/CommandSet.ini"), "CommandSet")
        legacy_sets: Dict[str, List[str]] = {}
        seen_cset_lower: set[str] = set()
        for cs in cset_blocks:
            cname = cs.name.strip()
            if not cname or cname.lower() in seen_cset_lower:
                raise DataTablesExportError(f"CommandSet.ini: empty or duplicate {cname!r}")
            seen_cset_lower.add(cname.lower())
            _check_unique_lower_fields(cs, f"CommandSet {cname}")
            for raw_slot_key in cs.fields:
                sk = raw_slot_key.strip()
                if not sk.isascii() or not sk.isdigit() or len(sk) > 2:
                    raise DataTablesExportError(f"CommandSet {cname}: invalid slot key {raw_slot_key!r}")
                sidx = int(sk)
                if sk != str(sidx) or not (1 <= sidx <= MAX_COMMAND_CARD_SLOTS):
                    raise DataTablesExportError(
                        f"CommandSet {cname}: non-canonical or out-of-range slot {raw_slot_key!r} (expected 1..{MAX_COMMAND_CARD_SLOTS})"
                    )
            slots: List[str] = []
            for slot_idx in range(1, MAX_COMMAND_CARD_SLOTS + 1):
                bname = _field_last(cs, str(slot_idx))
                if bname:
                    slots.append(bname.strip())
            legacy_sets[cname] = slots

        # Pre-pass objects dict for command_overlay input (carries roster_meta.can_capture + command_set).
        overlay_objects_in: Dict[str, Dict[str, object]] = {}
        for ob in raw_obj_blocks:
            udef = roster.UNIT_MAP.get(ob.name)
            overlay_objects_in[ob.name] = {
                "command_set": _field_last(ob, "CommandSet"),
                "roster_meta": {"can_capture": bool(udef.can_capture) if udef else False},
            }
        overlay = build_godot_command_overlay(legacy_buttons, legacy_sets, overlay_objects_in)
        cmd_overrides: Dict[str, str] = dict(overlay["object_command_set_overrides"])

        # Enrich buttons with exhaustive typed `ui_kind` from UI_COMMAND_KIND_MAP.
        final_buttons: Dict[str, Dict[str, object]] = {}
        for bname, binfo in sorted(overlay["command_buttons"].items()):
            raw_cmd = str(binfo.get("command") or "").strip()
            if raw_cmd not in UI_COMMAND_KIND_MAP:
                raise DataTablesExportError(
                    f"CommandButton {bname!r} has unmapped Command {raw_cmd!r}"
                )
            entry = dict(binfo)
            entry["ui_kind"] = UI_COMMAND_KIND_MAP[raw_cmd]
            final_buttons[bname] = dict(sorted(entry.items()))

        final_sets: Dict[str, List[str]] = {
            cname: list(slots) for cname, slots in sorted(overlay["command_sets"].items())
        }

        world_role_map = {w["name"]: str(w["role"]) for w in roster.WORLD_OBJECTS}
        objects: Dict[str, Dict[str, object]] = {}
        seen_obj_lower: set[str] = set()
        for ob in raw_obj_blocks:
            oname = ob.name.strip()
            if not oname or oname.lower() in seen_obj_lower:
                raise DataTablesExportError(f"Object INI: empty or duplicate object {oname!r}")
            seen_obj_lower.add(oname.lower())
            bdef = roster.BUILDING_MAP.get(oname)
            udef = roster.UNIT_MAP.get(oname)

            if oname == "DefaultThingTemplate":
                category = "abstract_default"
                role: Optional[str] = None
            elif bdef is not None:
                category = "building"
                role = bdef.role
            elif udef is not None:
                category = "unit"
                role = udef.kind
            elif oname in world_role_map:
                category = "world"
                role = world_role_map[oname]
            else:
                raise DataTablesExportError(f"unknown Object {oname!r} not in roster")

            wset = ob.child("WeaponSet")
            weapon_slots: Dict[str, str] = {}
            seen_wslot_lower: set[str] = set()
            if wset is not None:
                for wval in (_field_values(wset, "Weapon") or []):
                    parts = wval.split(None, 1)
                    if len(parts) != 2:
                        raise DataTablesExportError(f"Object {oname}: malformed WeaponSet line {wval!r}")
                    sl = parts[0].strip()
                    if sl.lower() in seen_wslot_lower:
                        raise DataTablesExportError(f"Object {oname}: duplicate WeaponSet slot {sl!r}")
                    seen_wslot_lower.add(sl.lower())
                    weapon_slots[sl] = parts[1].strip()

            aset = ob.child("ArmorSet")
            armor_name = _field_last(aset, "Armor") if aset is not None else None
            prereq_blk = ob.child("Prerequisites")
            prereqs = (_field_last(prereq_blk, "Object") or "").split() if prereq_blk is not None else []
            # gen_ini_objects.py emits Geometry* as top-level Object fields.
            geom_shape_raw = _field_last(ob, "Geometry")
            geom_major_raw = _field_last(ob, "GeometryMajorRadius")
            geom_minor_raw = _field_last(ob, "GeometryMinorRadius")
            geom_height_raw = _field_last(ob, "GeometryHeight")
            geom_shape = _field_optional_nonempty(ob, "Geometry", "CYLINDER", f"Object {oname}").strip()
            geom_major = _parse_decimal_str(geom_major_raw, "GeometryMajorRadius", f"Object {oname}", min_val=Decimal(0)) if geom_major_raw is not None else "0"
            geom_minor = _parse_decimal_str(geom_minor_raw, "GeometryMinorRadius", f"Object {oname}", min_val=Decimal(0)) if geom_minor_raw is not None else geom_major
            geom_height = _parse_decimal_str(geom_height_raw, "GeometryHeight", f"Object {oname}", min_val=Decimal(0)) if geom_height_raw is not None else "0"

            draw_blk = next((m for m in ob.children_of("Draw")), None)
            model_name: Optional[str] = None
            if draw_blk is not None:
                dcs = draw_blk.child("DefaultConditionState")
                if dcs is not None:
                    raw_m = _field_last(dcs, "Model")
                    model_name = raw_m.strip() if raw_m is not None else None
            model_glb: Optional[str] = None
            if oname != "DefaultThingTemplate" and model_name:
                mstem = _validate_ascii_stem(model_name, f"Object {oname} model")
                model_glb = f"models/{mstem}.glb"

            body_blk = next((m for m in ob.children_of("Body")), None)
            max_hp = _parse_decimal_str(_field_last(body_blk, "MaxHealth"), "MaxHealth", f"Object {oname}", min_val=Decimal(0)) if (body_blk and _field_last(body_blk, "MaxHealth") is not None) else "0"
            init_hp = _parse_decimal_str(_field_last(body_blk, "InitialHealth"), "InitialHealth", f"Object {oname}", min_val=Decimal(0)) if (body_blk and _field_last(body_blk, "InitialHealth") is not None) else max_hp
            if Decimal(init_hp) > Decimal(max_hp):
                raise DataTablesExportError(f"Object {oname}: InitialHealth {init_hp} > MaxHealth {max_hp}")

            # Extract top-level `Locomotor = SET_NORMAL <name>` first (gen_ini_objects.py:406).
            locomotor_name: Optional[str] = None
            top_loco = _field_last(ob, "Locomotor")
            if top_loco:
                lparts = top_loco.split()
                locomotor_name = lparts[1].strip() if len(lparts) >= 2 else lparts[0].strip()

            # Extract module behavior metadata cleanly
            modules_list: List[str] = []
            turret_turn_rate: Optional[str] = None
            turret_pitch_rate: Optional[str] = None
            auto_deposit: Optional[Dict[str, object]] = None
            heal_aura: Optional[Dict[str, object]] = None
            supply_source_boxes: Optional[int] = None
            garrison_max = 0
            transport_slots = udef.transport_slots if udef is not None else 0
            production: Optional[Dict[str, object]] = None
            special_power_name: Optional[str] = None
            physics_mass: Optional[str] = None
            lifetime_ticks: Optional[int] = None
            death_fx: Optional[str] = None
            death_ocl: Optional[str] = None
            is_radar_provider = False
            is_supply_center = False
            seen_single_mods: set[str] = set()

            for m in ob.module_blocks():
                mcls = m.module_class_name()
                if mcls in _SINGLE_INSTANCE_MODULES:
                    if mcls in seen_single_mods:
                        raise DataTablesExportError(f"Object {oname}: duplicate module {mcls!r}")
                    seen_single_mods.add(mcls)
                modules_list.append(mcls)
                if mcls in ("AIUpdateInterface", "DozerAIUpdate", "JetAIUpdate", "SupplyTruckAIUpdate"):
                    if locomotor_name is None:
                        if _field_last(m, "LocomotorSet"):
                            parts = str(_field_last(m, "LocomotorSet")).split()
                            if len(parts) >= 2:
                                locomotor_name = parts[1].strip()
                        elif _field_last(m, "Locomotor"):
                            locomotor_name = str(_field_last(m, "Locomotor")).strip()
                    for ch in m.children:
                        if ch.type == "Turret":
                            if _field_last(ch, "TurretTurnRate") is not None:
                                turret_turn_rate = _parse_decimal_str(_field_last(ch, "TurretTurnRate"), "TurretTurnRate", f"Object {oname}", min_val=Decimal(0))
                            if _field_last(ch, "TurretPitchRate") is not None:
                                turret_pitch_rate = _parse_decimal_str(_field_last(ch, "TurretPitchRate"), "TurretPitchRate", f"Object {oname}", min_val=Decimal(0))
                elif mcls == "LocomotorSet" and locomotor_name is None:
                    loco_raw = _field_last(m, "Locomotor")
                    if loco_raw:
                        locomotor_name = loco_raw.strip()
                elif mcls == "AutoDepositUpdate":
                    period_ms_str = _field_last(m, "DepositTiming")
                    period_ticks = _parse_ms_ticks(period_ms_str, "DepositTiming", f"Object {oname}")
                    if period_ticks <= 0:
                        raise DataTablesExportError(f"Object {oname}: AutoDepositUpdate DepositTiming must be > 0")
                    auto_deposit = {
                        "amount": _parse_int(_field_optional_nonempty(m, "DepositAmount", "0", f"Object {oname}"), "DepositAmount", f"Object {oname}", min_val=0),
                        "pays_only_when_complete": True,
                        "pays_only_when_non_neutral": True,
                        "period_ticks": period_ticks,
                    }
                elif mcls == "AutoHealBehavior":
                    delay_ms_str = _field_last(m, "HealingDelay")
                    period_ticks = _parse_ms_ticks(delay_ms_str, "HealingDelay", f"Object {oname}")
                    if period_ticks <= 0:
                        raise DataTablesExportError(f"Object {oname}: AutoHealBehavior HealingDelay must be > 0")
                    heal_aura = {
                        "active_in_port": True,
                        "amount": _parse_int(_field_optional_nonempty(m, "HealingAmount", "0", f"Object {oname}"), "HealingAmount", f"Object {oname}", min_val=0),
                        "period_ticks": period_ticks,
                        "radius": _parse_decimal_str(_field_optional_nonempty(m, "Radius", "0", f"Object {oname}"), "Radius", f"Object {oname}", min_val=Decimal(0)),
                    }
                elif mcls == "SupplyWarehouseDockUpdate":
                    supply_source_boxes = _parse_int(_field_last(m, "StartingBoxes"), "StartingBoxes", f"Object {oname}", min_val=1)
                elif mcls in ("SupplyCenterDockUpdate", "SupplyCenterCreate"):
                    is_supply_center = True
                elif mcls == "GarrisonContain":
                    garrison_max = _parse_int(_field_optional_nonempty(m, "ContainMax", "0", f"Object {oname}"), "ContainMax", f"Object {oname}", min_val=0)
                elif mcls == "TransportContain":
                    t_slots = _parse_int(_field_optional_nonempty(m, "Slots", "0", f"Object {oname}"), "Slots", f"Object {oname}", min_val=0)
                    transport_slots = max(transport_slots, t_slots)
                elif mcls == "ProductionUpdate":
                    max_q = _parse_int(_field_optional_nonempty(m, "MaxQueueEntries", "9", f"Object {oname}"), "MaxQueueEntries", f"Object {oname}", min_val=1)
                    if production is None:
                        production = {
                            "exit_offset": ["0", "0", "0"],
                            "max_queue": max_q,
                            "rally_offset": ["0", "0", "0"],
                        }
                    else:
                        production["max_queue"] = max_q
                elif mcls == "DefaultProductionExitUpdate":
                    if production is None:
                        production = {"exit_offset": ["0", "0", "0"], "max_queue": 9, "rally_offset": ["0", "0", "0"]}
                    if _field_last(m, "UnitCreatePoint") is not None:
                        production["exit_offset"] = _parse_xyz_triple(_field_last(m, "UnitCreatePoint"), "UnitCreatePoint", f"Object {oname}")
                    if _field_last(m, "NaturalRallyPoint") is not None:
                        production["rally_offset"] = _parse_xyz_triple(_field_last(m, "NaturalRallyPoint"), "NaturalRallyPoint", f"Object {oname}")
                elif mcls == "OCLSpecialPower":
                    sp_raw = _field_last(m, "SpecialPowerTemplate")
                    if sp_raw:
                        special_power_name = sp_raw.strip()
                        if special_power_name in powers:
                            existing = powers[special_power_name]["provider_building"]
                            if existing is not None and existing != oname:
                                raise DataTablesExportError(
                                    f"SpecialPower {special_power_name!r} has multiple provider buildings: {existing!r} and {oname!r}"
                                )
                            powers[special_power_name]["provider_building"] = oname
                elif mcls == "RadarUpgrade":
                    is_radar_provider = True
                elif mcls == "PhysicsBehavior":
                    if _field_last(m, "Mass") is not None:
                        physics_mass = _parse_decimal_str(_field_last(m, "Mass"), "Mass", f"Object {oname}", positive=True)
                elif mcls == "LifetimeUpdate":
                    min_lt = _field_optional_nonempty(m, "MinLifetime", "0", f"Object {oname}")
                    lifetime_ticks = _parse_ms_ticks(min_lt, "MinLifetime", f"Object {oname}")
                elif mcls == "FXListDie":
                    fx_raw = _field_last(m, "DeathFX")
                    if fx_raw:
                        parts = fx_raw.split()
                        death_fx = parts[-1].strip()
                elif mcls in ("DestroyDie", "CreateObjectDie"):
                    ocl_raw = _field_last(m, "OCL")
                    if ocl_raw:
                        parts = ocl_raw.split()
                        death_ocl = parts[-1].strip()

            # Check roster fallback for locomotor when LocomotorSet is a sibling block
            if locomotor_name is None and udef is not None:
                locomotor_name = udef.locomotor

            kind_of = (_field_last(ob, "KindOf") or "").split()
            if oname == "SupplyDock" and "SUPPLY_SOURCE" not in kind_of:
                kind_of.append("SUPPLY_SOURCE")

            if special_power_name and special_power_name in powers and powers[special_power_name]["provider_building"] is None:
                powers[special_power_name]["provider_building"] = oname

            raw_cmd_set = _field_last(ob, "CommandSet")
            eff_cmd_set = cmd_overrides.get(oname, raw_cmd_set)

            harvest_boxes = max(2, udef.supply_capacity // 100) if (udef is not None and udef.supply_capacity > 0) else 0
            wmount_base = weapon_mounts.get(model_name, {"barrel_count": 0, "has_turret": False, "muzzle_pivots": [], "pitch_pivot": None, "turret_pivot": None}) if (oname != "DefaultThingTemplate" and model_name) else {"barrel_count": 0, "has_turret": False, "muzzle_pivots": [], "pitch_pivot": None, "turret_pivot": None}
            weapon_mount = dict(wmount_base)
            weapon_mount["pitch_rate_deg_per_sec"] = turret_pitch_rate
            weapon_mount["turret_turn_rate_deg_per_sec"] = turret_turn_rate

            demo_trap_cfg = dict(PORT_DEFINED["insurgent_demo_trap_fix"]) if oname == "InsurgentDemoTrap" else None

            objects[oname] = {
                "armor": armor_name,
                "auto_deposit": auto_deposit,
                "build_cost": _parse_int(_field_optional_nonempty(ob, "BuildCost", "0", f"Object {oname}"), "BuildCost", f"Object {oname}", min_val=0),
                "build_time_sec": _parse_decimal_str(_field_optional_nonempty(ob, "BuildTime", "0", f"Object {oname}"), "BuildTime", f"Object {oname}", min_val=Decimal(0)),
                "can_build": oname in _CAN_BUILD_UNITS,
                "can_capture": bool(udef.can_capture) if udef is not None else False,
                "can_heal": bool(udef.can_heal) if udef is not None else False,
                "can_stealth": bool(udef.can_stealth) if udef is not None else False,
                "category": category,
                "command_set": eff_cmd_set,
                "crush_level": udef.crush_level if udef is not None else 0,
                "death_fx": death_fx,
                "death_ocl": death_ocl,
                "demo_trap": demo_trap_cfg,
                "display_key": _field_last(ob, "DisplayName"),
                "energy_production": _parse_int(_field_optional_nonempty(ob, "EnergyProduction", "0", f"Object {oname}"), "EnergyProduction", f"Object {oname}"),
                "garrison_max": garrison_max,
                "geometry": {
                    "height": geom_height,
                    "major_radius": geom_major,
                    "minor_radius": geom_minor,
                    "shape": geom_shape,
                },
                "harvest_boxes": harvest_boxes,
                "heal_aura": heal_aura,
                "initial_health": init_hp,
                "is_garrison": bool(bdef.is_garrison) if bdef is not None else (garrison_max > 0),
                "is_hero": bool(udef.is_hero) if udef is not None else False,
                "is_radar_provider": is_radar_provider,
                "is_supply_center": is_supply_center,
                "kind_of": kind_of,
                "lifetime_ticks": lifetime_ticks,
                "locomotor": locomotor_name,
                "max_boxes": harvest_boxes,
                "max_health": max_hp,
                "model": model_name,
                "model_glb": model_glb,
                "modules": sorted(set(modules_list)),
                "name": oname,
                "physics_mass": physics_mass,
                "prereqs": prereqs,
                "production": production,
                "role": role,
                "scale": _parse_decimal_str(_field_optional_nonempty(ob, "Scale", "1", f"Object {oname}"), "Scale", f"Object {oname}", positive=True),
                "shroud_clearing_range": _parse_decimal_str(_field_optional_nonempty(ob, "ShroudClearingRange", "0", f"Object {oname}"), "ShroudClearingRange", f"Object {oname}", min_val=Decimal(0)),
                "side": _field_last(ob, "Side"),
                "special_power": special_power_name,
                "supply_capacity": udef.supply_capacity if udef is not None else 0,
                "supply_source_boxes": supply_source_boxes,
                "transport_slots": transport_slots,
                "vision_range": _parse_decimal_str(_field_optional_nonempty(ob, "VisionRange", "0", f"Object {oname}"), "VisionRange", f"Object {oname}", min_val=Decimal(0)),
                "voice_attack": _field_last(ob, "VoiceAttack"),
                "voice_move": _field_last(ob, "VoiceMove"),
                "voice_select": _field_last(ob, "VoiceSelect"),
                "weapon_mount": dict(sorted(weapon_mount.items())),
                "weapon_slots": dict(sorted(weapon_slots.items())),
            }

        # --- Upgrades (14) ---
        upg_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Upgrade.ini"), "Upgrade")
        upgrades: Dict[str, Dict[str, object]] = {}
        seen_upg_lower: set[str] = set()
        for ub in upg_blocks:
            uname = ub.name.strip()
            if not uname or uname.lower() in seen_upg_lower:
                raise DataTablesExportError(f"Upgrade.ini: empty or duplicate {uname!r}")
            seen_upg_lower.add(uname.lower())
            if uname not in UPGRADE_EFFECTS:
                raise DataTablesExportError(f"Upgrade {uname!r} missing from UPGRADE_EFFECTS")
            ue = UPGRADE_EFFECTS[uname]
            bt_str = _parse_decimal_str(_field_last(ub, "BuildTime"), "BuildTime", f"Upgrade {uname}", positive=True)
            with localcontext() as dctx:
                dctx.prec = 50
                ticks_dec = Decimal(bt_str) * Decimal(30)
            if ticks_dec != ticks_dec.to_integral_value():
                raise DataTablesExportError(f"Upgrade {uname}: BuildTime {bt_str} not exact 30Hz ticks")
            upg_btn = f"CB_Upg_{uname}"
            sets_with = sorted(cs for cs, bl in final_sets.items() if upg_btn in bl)
            buildings_with = sorted(
                on for on, od in objects.items() if od["command_set"] in sets_with and od["category"] == "building"
            )
            upgrades[uname] = {
                "build_cost": _parse_int(_field_last(ub, "BuildCost"), "BuildCost", f"Upgrade {uname}", min_val=0),
                "build_ticks": int(ticks_dec),
                "build_time_sec": bt_str,
                "button_image": (_field_last(ub, "ButtonImage") or "").strip(),
                "desc_key": f"UPGRADE:{uname}_DESC",
                "display_key": (_field_last(ub, "DisplayName") or f"UPGRADE:{uname}").strip(),
                "effect": {
                    "kind": ue["kind"],
                    "params": ue["params"],
                },
                "name": uname,
                "prereq": ue["prereq"],
                "purchase_sites": {
                    "buildings": buildings_with,
                    "button": upg_btn,
                    "command_sets": sets_with,
                },
                "truthful_desc": str(ue["truthful_desc"]),
                "type": _field_optional_nonempty(ub, "Type", "PLAYER", f"Upgrade {uname}").strip(),
            }

        # --- Ranks (parsed before factions so initial SPP uses Rank 1 dynamically) ---
        rank_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Rank.ini"), "Rank")
        ranks_raw: List[Dict[str, object]] = []
        seen_rank_levels: set[int] = set()
        for rb in rank_blocks:
            lvl = _parse_int(rb.name, "Rank", "Rank.ini", min_val=1)
            if lvl in seen_rank_levels:
                raise DataTablesExportError(f"Rank.ini: duplicate rank level {lvl}")
            seen_rank_levels.add(lvl)
            ranks_raw.append(
                {
                    "level": lvl,
                    "rank_name_key": (_field_last(rb, "RankName") or "").strip(),
                    "science_points_granted": _parse_int(_field_last(rb, "SciencePurchasePointsGranted"), "SciencePurchasePointsGranted", f"Rank {rb.name}", min_val=0),
                    "skill_points_needed": _parse_int(_field_last(rb, "SkillPointsNeeded"), "SkillPointsNeeded", f"Rank {rb.name}", min_val=0),
                }
            )
        ranks = sorted(ranks_raw, key=lambda r: int(r["level"]))  # type: ignore[arg-type]
        rank1 = next((r for r in ranks if r["level"] == 1), None)
        if rank1 is None:
            raise DataTablesExportError("Rank.ini: missing Rank 1")
        rank1_spp = int(rank1["science_points_granted"])  # type: ignore[arg-type]

        # --- Factions, Multiplayer settings & Campaigns ---
        pt_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/PlayerTemplate.ini"), "PlayerTemplate")
        pt_by_side: Dict[str, ini_reader.IniBlock] = {}
        seen_pt_lower: set[str] = set()
        for pt in pt_blocks:
            side_key = (_field_last(pt, "Side") or "").strip()
            if not side_key:
                raise DataTablesExportError(f"PlayerTemplate {pt.name!r}: missing Side")
            if side_key.lower() in seen_pt_lower:
                raise DataTablesExportError(f"PlayerTemplate.ini: duplicate Side {side_key!r}")
            seen_pt_lower.add(side_key.lower())
            pt_by_side[side_key] = pt

        factions_out: Dict[str, Dict[str, object]] = {}
        for side in roster.PLAYABLE_FACTIONS:
            fdef = roster.FACTIONS[side]
            pt = pt_by_side.get(side)
            if pt is None:
                raise DataTablesExportError(f"PlayerTemplate.ini missing playable side {side!r}")
            grantables: List[str] = []
            seen_g: set[str] = set()
            for rkey in ("PurchaseScienceCommandSetRank1", "PurchaseScienceCommandSetRank3", "PurchaseScienceCommandSetRank8"):
                cset_name = _field_last(pt, rkey)
                if not cset_name or cset_name not in final_sets:
                    raise DataTablesExportError(f"PlayerTemplate {side}: unknown {rkey}={cset_name!r}")
                for btn_name in final_sets[cset_name]:
                    btn = final_buttons.get(btn_name)
                    sci_name = str(btn.get("target_science") or "").strip() if btn else ""
                    if sci_name and sci_name not in seen_g:
                        seen_g.add(sci_name)
                        grantables.append(sci_name)
            sw_bldg = next((b.name for b in roster.BUILDINGS_BY_SIDE[side] if b.role == "superweapon"), None)
            sw_power = roster.BUILDING_MAP[sw_bldg].special_power if (sw_bldg and sw_bldg in roster.BUILDING_MAP) else None
            factions_out[side] = {
                "accent_color": list(fdef["accent_color"]),
                "ambient_music": str(fdef["ambient_music"]),
                "base_defense": str(fdef["base_defense"]),
                "beacon": str(fdef["beacon"]),
                "combat_music": str(fdef["combat_music"]),
                "desc_key": str(fdef["desc_key"]),
                "display_key": str(fdef["display_key"]),
                "display_name": str(fdef["display_name"]),
                "emblem_image": str(fdef["emblem_image"]),
                "grantable_sciences": grantables,
                "harvester": str(fdef["harvester"]),
                "initial_science_purchase_points": _parse_int(_field_optional_nonempty(pt, "IntrinsicSciencePurchasePoints", "1", f"PlayerTemplate {side}"), "IntrinsicSciencePurchasePoints", f"PlayerTemplate {side}", min_val=0) + rank1_spp,
                "intrinsic_sciences": (_field_last(pt, "IntrinsicSciences") or "").split(),
                "load_image": str(fdef["load_image"]),
                "portrait_image": str(fdef["portrait_image"]),
                "primary_color": list(fdef["primary_color"]),
                "score_image": str(fdef["score_image"]),
                "score_music": str(fdef["score_music"]),
                "secondary_color": list(fdef["secondary_color"]),
                "short_code": str(fdef["short_code"]),
                "side": side,
                "skirmish_side": str(fdef["skirmish_side"]),
                "starting_building": str(fdef["starting_building"]),
                "starting_unit": str(fdef["starting_unit"]),
                "superweapon_building": sw_bldg,
                "superweapon_power": sw_power,
                "template_name": str(fdef["template_name"]),
                "uses_power": bool(fdef["uses_power"]),
                "voice_prefix": str(fdef["voice_prefix"]),
            }

        # Populate science -> faction_side strictly from PlayerTemplate intrinsic/grantable lists.
        for side, finfo in factions_out.items():
            for sname in list(finfo["intrinsic_sciences"]) + list(finfo["grantable_sciences"]):  # type: ignore[arg-type]
                if sname not in sciences:
                    raise DataTablesExportError(f"PlayerTemplate {side}: unknown science {sname!r}")
                existing_side = sciences[sname]["faction_side"]
                if existing_side is not None and existing_side != side:
                    raise DataTablesExportError(
                        f"Science {sname!r} assigned to multiple factions: {existing_side!r} and {side!r}"
                    )
                sciences[sname]["faction_side"] = side

        mp_blocks = parse_file("Data/INI/Multiplayer.ini")
        mp_colors: List[Dict[str, object]] = []
        seen_color_lower: set[str] = set()
        for c in ini_reader.blocks_of_type(mp_blocks, "MultiplayerColor"):
            cname = c.name.strip()
            if not cname or cname.lower() in seen_color_lower:
                raise DataTablesExportError(f"Multiplayer.ini: empty or duplicate MultiplayerColor {cname!r}")
            seen_color_lower.add(cname.lower())
            mp_colors.append(
                {
                    "name": cname,
                    "rgb": _parse_rgb(_field_last(c, "RGBColor"), f"MultiplayerColor {cname}"),
                    "tooltip_key": (_field_last(c, "TooltipName") or "").strip(),
                }
            )
        money_choices: List[Dict[str, object]] = []
        seen_money_vals: set[int] = set()
        for m in ini_reader.blocks_of_type(mp_blocks, "MultiplayerStartingMoneyChoice"):
            val = _parse_int(_field_last(m, "Value"), "Value", "MultiplayerStartingMoneyChoice", min_val=0)
            if val in seen_money_vals:
                raise DataTablesExportError(f"Multiplayer.ini: duplicate starting money choice {val}")
            seen_money_vals.add(val)
            money_choices.append(
                {
                    "default": _parse_bool(_field_last(m, "Default"), "Default", "MultiplayerStartingMoneyChoice"),
                    "value": val,
                }
            )
        default_money = [m["value"] for m in money_choices if m["default"]]
        if len(default_money) != 1:
            raise DataTablesExportError(f"expected exactly 1 default starting money choice, got {default_money}")
        mp_set_blocks = ini_reader.blocks_of_type(mp_blocks, "MultiplayerSettings")
        if len(mp_set_blocks) != 1:
            raise DataTablesExportError(
                f"Multiplayer.ini: expected exactly 1 MultiplayerSettings block, got {len(mp_set_blocks)}"
            )
        mp_set_blk = mp_set_blocks[0]
        mp_settings = {
            "max_beacons_per_player": _parse_int(_field_last(mp_set_blk, "MaxBeaconsPerPlayer"), "MaxBeaconsPerPlayer", "MultiplayerSettings"),
            "show_random_color": _parse_bool(_field_last(mp_set_blk, "ShowRandomColor"), "ShowRandomColor", "MultiplayerSettings"),
            "show_random_player_template": _parse_bool(_field_last(mp_set_blk, "ShowRandomPlayerTemplate"), "ShowRandomPlayerTemplate", "MultiplayerSettings"),
            "show_random_start_pos": _parse_bool(_field_last(mp_set_blk, "ShowRandomStartPos"), "ShowRandomStartPos", "MultiplayerSettings"),
            "start_countdown_seconds": _parse_int(_field_last(mp_set_blk, "StartCountdownTimer"), "StartCountdownTimer", "MultiplayerSettings"),
            "use_shroud": _parse_bool(_field_last(mp_set_blk, "UseShroud"), "UseShroud", "MultiplayerSettings"),
        }

        camp_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Campaign.ini"), "Campaign")
        campaigns: List[Dict[str, object]] = []
        seen_camp_lower: set[str] = set()
        for cb in camp_blocks:
            cid = cb.name.strip()
            if not cid or cid.lower() in seen_camp_lower:
                raise DataTablesExportError(f"Campaign.ini: empty or duplicate Campaign {cid!r}")
            seen_camp_lower.add(cid.lower())
            missions: List[Dict[str, object]] = []
            seen_mission_lower: set[str] = set()
            for m in cb.children_of("Mission"):
                mid = m.name.strip()
                if not mid or mid.lower() in seen_mission_lower:
                    raise DataTablesExportError(f"Campaign {cid}: empty or duplicate Mission {mid!r}")
                seen_mission_lower.add(mid.lower())
                raw_map = _field_last(m, "Map") or ""
                map_id = _extract_map_id(raw_map, f"Campaign {cid}.{mid}")
                unit_key_fields = [k for k in m.fields if k.lower().startswith("unitnames")]

                def _unit_key_sort(k: str) -> Tuple[int, int, str]:
                    suf = k[9:]
                    if suf.isascii() and suf.isdigit():
                        return (0, int(suf), k)
                    return (1, 0, k)

                unit_keys = [
                    str(_field_last(m, k)).strip()
                    for k in sorted(unit_key_fields, key=_unit_key_sort)
                    if _field_last(m, k)
                ]
                missions.append(
                    {
                        "id": mid,
                        "location_key": (_field_last(m, "LocationNameLabel") or "").strip(),
                        "map_id": map_id,
                        "name_key": (_field_last(m, "GeneralName") or "").strip(),
                        "objective_key": (_field_last(m, "ObjectiveLine0") or "").strip(),
                        "unit_name_keys": unit_keys,
                    }
                )
            campaigns.append(
                {
                    "id": cid,
                    "is_challenge": _parse_bool(_field_optional_nonempty(cb, "IsChallengeCampaign", "No", f"Campaign {cid}"), "IsChallengeCampaign", f"Campaign {cid}"),
                    "missions": missions,
                    "name_key": (_field_last(cb, "CampaignNameLabel") or "").strip(),
                    "player_faction": (_field_last(cb, "PlayerFaction") or "").strip(),
                }
            )

        # --- GameData (merge Data/INI/GameData.ini overrides over Default/GameData.ini) ---
        gd_default_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Default/GameData.ini"), "GameData")
        if len(gd_default_blocks) != 1:
            raise DataTablesExportError("Default/GameData.ini must contain exactly 1 GameData block")
        _check_unique_lower_fields(gd_default_blocks[0], "Default/GameData.ini")
        gd_merged_fields: Dict[str, List[str]] = {k: list(v) for k, v in gd_default_blocks[0].fields.items()}
        if "Data/INI/GameData.ini" in texts:
            gd_ov_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/GameData.ini"), "GameData")
            if len(gd_ov_blocks) != 1:
                raise DataTablesExportError("GameData.ini must contain exactly 1 GameData block")
            _check_unique_lower_fields(gd_ov_blocks[0], "GameData.ini")
            for ok_name, ok_vals in gd_ov_blocks[0].fields.items():
                matching = [ek for ek in gd_merged_fields if ek.lower() == ok_name.lower()]
                for ek in matching:
                    if ek != ok_name:
                        del gd_merged_fields[ek]
                gd_merged_fields[ok_name] = list(ok_vals)
        gd = ini_reader.IniBlock(type="GameData", name="", line=1, fields=gd_merged_fields, children=[])

        water_sets: Dict[str, Dict[str, object]] = {}
        seen_water_lower: set[str] = set()
        for wb in ini_reader.blocks_of_type(parse_file("Data/INI/Water.ini"), "WaterSet"):
            wname = wb.name.strip()
            if not wname or wname.lower() in seen_water_lower:
                raise DataTablesExportError(f"Water.ini: empty or duplicate WaterSet {wname!r}")
            seen_water_lower.add(wname.lower())
            water_sets[wname] = {
                "diffuse_color": _parse_rgb(_field_last(wb, "DiffuseColor"), f"WaterSet {wname}"),
                "sky_texels_per_unit": _parse_decimal_str(_field_last(wb, "SkyTexelsPerUnit"), "SkyTexelsPerUnit", f"WaterSet {wname}", min_val=Decimal(0)),
                "sky_texture": _texture_to_png_name(_field_last(wb, "SkyTexture") or "", f"WaterSet {wname}"),
                "transparent_diffuse_color": _parse_rgb(_field_last(wb, "TransparentDiffuseColor"), f"WaterSet {wname}"),
                "u_scroll_per_ms": _parse_decimal_str(_field_last(wb, "UScrollPerMS"), "UScrollPerMS", f"WaterSet {wname}"),
                "v_scroll_per_ms": _parse_decimal_str(_field_last(wb, "VScrollPerMS"), "VScrollPerMS", f"WaterSet {wname}"),
                "water_repeat_count": _parse_int(_field_last(wb, "WaterRepeatCount"), "WaterRepeatCount", f"WaterSet {wname}", min_val=1),
                "water_texture": _texture_to_png_name(_field_last(wb, "WaterTexture") or "", f"WaterSet {wname}"),
            }
        weather_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Weather.ini"), "Weather")
        if len(weather_blocks) != 1:
            raise DataTablesExportError(f"Weather.ini: expected 1 Weather block, got {len(weather_blocks)}")
        wt = weather_blocks[0]
        weather = {
            "snow_amplitude": _parse_decimal_str(_field_last(wt, "SnowAmplitude"), "SnowAmplitude", "Weather"),
            "snow_box_density": _parse_decimal_str(_field_last(wt, "SnowBoxDensity"), "SnowBoxDensity", "Weather"),
            "snow_box_dimensions": _parse_decimal_str(_field_last(wt, "SnowBoxDimensions"), "SnowBoxDimensions", "Weather"),
            "snow_enabled": _parse_bool(_field_last(wt, "SnowEnabled"), "SnowEnabled", "Weather"),
            "snow_frequency_scale_x": _parse_decimal_str(_field_last(wt, "SnowFrequencyScaleX"), "SnowFrequencyScaleX", "Weather"),
            "snow_frequency_scale_y": _parse_decimal_str(_field_last(wt, "SnowFrequencyScaleY"), "SnowFrequencyScaleY", "Weather"),
            "snow_quad_size": _parse_decimal_str(_field_last(wt, "SnowQuadSize"), "SnowQuadSize", "Weather"),
            "snow_texture": _texture_to_png_name(_field_last(wt, "SnowTexture") or "", "Weather"),
            "snow_velocity": _parse_decimal_str(_field_last(wt, "SnowVelocity"), "SnowVelocity", "Weather"),
        }
        lod_presets: Dict[str, Dict[str, Any]] = {}
        seen_lod_lower: set[str] = set()
        for lb in ini_reader.blocks_of_type(parse_file("Data/INI/GameLOD.ini"), "StaticGameLOD"):
            lname = lb.name.strip()
            if not lname or lname.lower() in seen_lod_lower:
                raise DataTablesExportError(f"GameLOD.ini: empty or duplicate StaticGameLOD {lname!r}")
            seen_lod_lower.add(lname.lower())
            lod_presets[lname] = _fields_to_json(lb)
        if "Data/INI/Credits.ini" not in texts:
            raise DataTablesExportError("missing required INI file 'Data/INI/Credits.ini'")
        credits_data = _parse_credits_ordered(texts["Data/INI/Credits.ini"])

        # --- AI Profiles ---
        ai_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/AIData.ini"), "AIData")
        if len(ai_blocks) != 1:
            raise DataTablesExportError(f"AIData.ini: expected 1 AIData block, got {len(ai_blocks)}")
        aib = ai_blocks[0]
        ai_global = _fields_to_json(aib)
        side_info_map: Dict[str, ini_reader.IniBlock] = {}
        seen_si_lower: set[str] = set()
        for c in aib.children_of("SideInfo"):
            if c.name.lower() in seen_si_lower:
                raise DataTablesExportError(f"AIData.ini: duplicate SideInfo {c.name!r}")
            seen_si_lower.add(c.name.lower())
            side_info_map[c.name] = c
        build_list_map: Dict[str, ini_reader.IniBlock] = {}
        seen_bl_lower: set[str] = set()
        for c in aib.children_of("SkirmishBuildList"):
            if c.name.lower() in seen_bl_lower:
                raise DataTablesExportError(f"AIData.ini: duplicate SkirmishBuildList {c.name!r}")
            seen_bl_lower.add(c.name.lower())
            build_list_map[c.name] = c
        ai_factions: Dict[str, Dict[str, object]] = {}
        for side in roster.PLAYABLE_FACTIONS:
            si = side_info_map.get(side)
            bl = build_list_map.get(side)
            spec = gen_scb.FACTION_AI_SPECS.get(side)
            if si is None or bl is None or spec is None:
                raise DataTablesExportError(f"missing AI SideInfo/SkirmishBuildList/FACTION_AI_SPECS for {side!r}")
            skill_set_blk = si.child("SkillSet1")
            skill_set = (_field_values(skill_set_blk, "Science") or []) if skill_set_blk is not None else []
            build_list: List[Dict[str, object]] = []
            for st in bl.children_of("Structure"):
                loc = _parse_xy_pair(_field_last(st, "Location"), "Location", f"SkirmishBuildList {side}.{st.name}")
                build_list.append(
                    {
                        "automatically_build": _parse_bool(_field_optional_nonempty(st, "AutomaticallyBuild", "Yes", st.name), "AutomaticallyBuild", st.name),
                        "initially_built": _parse_bool(_field_optional_nonempty(st, "InitiallyBuilt", "No", st.name), "InitiallyBuilt", st.name),
                        "rebuilds": _parse_int(_field_optional_nonempty(st, "Rebuilds", "0", st.name), "Rebuilds", st.name),
                        "structure": (_field_last(st, "Name") or st.name).strip(),
                        "x": loc[0],
                        "y": loc[1],
                    }
                )
            radar_upg = _RADAR_UPGRADE_BY_SIDE[side]
            upg_priorities: List[str] = [radar_upg]
            for u_name in spec["upgrades"]:  # type: ignore[union-attr]
                if str(u_name) not in upg_priorities:
                    upg_priorities.append(str(u_name))
            teams_out: List[Dict[str, object]] = []
            for t in spec["teams"]:  # type: ignore[union-attr]
                teams_out.append(
                    {
                        "delay_s": int(t["delay"]),
                        "is_defense": bool(t["is_defense"]),
                        "key": str(t["key"]),
                        "max_instances": int(t["max_instances"]),
                        "min_credits": int(t["min_credits"]),
                        "path": t["path"],
                        "prereq_obj": str(t["prereq_obj"]),
                        "priority": int(t["priority"]),
                        "units": [
                            {"max_count": int(mx), "min_count": int(mn), "template": str(un)}
                            for un, mn, mx in t["units"]
                        ],
                    }
                )
            ai_factions[side] = {
                "base_defense_structure": (_field_last(si, "BaseDefenseStructure1") or "").strip(),
                "build_list": build_list,
                "general_powers": list(spec["general_powers"]),  # type: ignore[arg-type]
                "resource_gatherers": {
                    "easy": _parse_int(_field_last(si, "ResourceGatherersEasy"), "ResourceGatherersEasy", f"SideInfo {side}"),
                    "hard": _parse_int(_field_last(si, "ResourceGatherersHard"), "ResourceGatherersHard", f"SideInfo {side}"),
                    "normal": _parse_int(_field_last(si, "ResourceGatherersNormal"), "ResourceGatherersNormal", f"SideInfo {side}"),
                },
                "skill_set": [s.strip() for s in skill_set],
                "superweapon": str(spec["superweapon"]),
                "supply_building": str(spec["supply_building"]),
                "teams": teams_out,
                "upgrade_priorities": upg_priorities,
            }

        # --- Strings (omitting legacy GUI:Command&ConquerGenerals + applying truthful overrides) ---
        if strings_map is None:
            strings_out = dict(gen_strings.build_strings())
        else:
            if not isinstance(strings_map, Mapping):
                raise DataTablesExportError("strings_map must be a mapping of str -> str")
            strings_out = {}
            for k, v in strings_map.items():
                if not isinstance(k, str) or not isinstance(v, str):
                    raise DataTablesExportError("strings_map keys and values must be strings")
                strings_out[k] = v

        for omit_k in OMITTED_LEGACY_STRING_KEYS:
            strings_out.pop(omit_k, None)
        for k, v in GODOT_EXTRA_STRINGS.items():
            strings_out[k] = v
        for k, v in TRUTHFUL_DESC_OVERRIDES.items():
            strings_out[k] = v
        for uname, uinfo in UPGRADE_EFFECTS.items():
            strings_out[f"UPGRADE:{uname}_DESC"] = str(uinfo["truthful_desc"])
        for sname, sinfo in PASSIVE_SCIENCE_EFFECTS.items():
            strings_out[f"SCIENCE:{sname}_DESC"] = str(sinfo["truthful_desc"])
        for pname, pinfo in POWER_EFFECT_PARAMS.items():
            strings_out[f"SP:{pname}_DESC"] = str(pinfo["truthful_desc"])

        # --- Input Defaults ---
        mouse_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Mouse.ini"), "Mouse")
        if len(mouse_blocks) != 1:
            raise DataTablesExportError(f"Mouse.ini: expected 1 Mouse block, got {len(mouse_blocks)}")
        input_defaults = _build_input_defaults(mouse_blocks[0])

        cam_max_h = _parse_decimal_str(_field_last(gd, "MaxCameraHeight"), "MaxCameraHeight", "GameData", positive=True)
        cam_min_h = _parse_decimal_str(_field_last(gd, "MinCameraHeight"), "MinCameraHeight", "GameData", min_val=Decimal(0))
        if Decimal(cam_min_h) > Decimal(cam_max_h):
            raise DataTablesExportError(f"GameData: MinCameraHeight {cam_min_h} > MaxCameraHeight {cam_max_h}")
        cam_pitch = _parse_decimal_str(_field_last(gd, "CameraPitch"), "CameraPitch", "GameData")
        if not (Decimal("0.1") <= Decimal(cam_pitch) <= Decimal("89.9")):
            raise DataTablesExportError(f"GameData: CameraPitch {cam_pitch} outside [0.1, 89.9]")

        tables: Dict[str, Dict[str, object]] = {
            "ai_profiles.data": {
                "factions": dict(sorted(ai_factions.items())),
                "global": ai_global,
                "schema_version": DATA_SCHEMA_VERSION,
            },
            "armor.data": armors_table,
            "commands.data": {
                "command_buttons": final_buttons,
                "command_sets": final_sets,
                "max_slots": MAX_COMMAND_CARD_SLOTS,
                "object_command_set_overrides": dict(sorted(cmd_overrides.items())),
                "schema_version": DATA_SCHEMA_VERSION,
            },
            "factions.data": {
                "campaigns": campaigns,
                "default_starting_money": default_money[0],
                "factions": dict(sorted(factions_out.items())),
                "multiplayer_colors": mp_colors,
                "multiplayer_settings": mp_settings,
                "schema_version": DATA_SCHEMA_VERSION,
                "starting_money_choices": money_choices,
            },
            "fx.data": {
                "damage_fx": damage_fx,
                "fx_lists": dict(sorted(fx_lists.items())),
                "particle_systems": dict(sorted(particle_systems.items())),
                "schema_version": DATA_SCHEMA_VERSION,
            },
            "gamedata.data": {
                "camera": {
                    "edge_scroll_px": 3,
                    "fov_deg": "50",
                    "initial_height": cam_max_h,
                    "max_height": cam_max_h,
                    "min_height": cam_min_h,
                    "pitch_deg": cam_pitch,
                    "pitch_max_deg": "89.9",
                    "pitch_min_deg": "0.1",
                    "wheel_zoom_step": "10",
                    "yaw_deg": _parse_decimal_str(_field_last(gd, "CameraYaw"), "CameraYaw", "GameData"),
                },
                "capture": dict(CAPTURE_PARAMS),
                "construction": {
                    "allowed_height_variation": _parse_decimal_str(_field_last(gd, "AllowedHeightVariationForBuilding"), "AllowedHeightVariationForBuilding", "GameData"),
                    "dozer_bored_idle_ticks": 150,
                    "dozer_bored_radius_ai": "225",
                    "dozer_bored_radius_human": "150",
                    "dozer_repair_rate_per_sec": "0.02",
                    "min_dist_from_edge": _parse_decimal_str(_field_last(gd, "MinDistFromEdgeOfMapForBuild"), "MinDistFromEdgeOfMapForBuild", "GameData"),
                },
                "credits": credits_data,
                "economy": {
                    "cancel_refund_percentage": "1",
                    "low_energy_max_speed": _parse_decimal_str(_field_last(gd, "MaxLowEnergyProductionSpeed"), "MaxLowEnergyProductionSpeed", "GameData"),
                    "low_energy_min_speed": _parse_decimal_str(_field_last(gd, "MinLowEnergyProductionSpeed"), "MinLowEnergyProductionSpeed", "GameData"),
                    "low_energy_penalty_modifier": _parse_decimal_str(_field_last(gd, "LowEnergyPenaltyModifier"), "LowEnergyPenaltyModifier", "GameData"),
                    "max_production_queue": 9,
                    "multiple_factory": _parse_decimal_str(_field_last(gd, "MultipleFactory"), "MultipleFactory", "GameData"),
                    "sell_duration_ticks": 180,
                    "sell_percentage": "1",
                    "supply_action_delay_ticks": 12,
                    "supply_box_value": 100,
                    "supply_scan_distance": 700,
                },
                "lod_presets": dict(sorted(lod_presets.items())),
                "move_hint_name": (_field_last(gd, "MoveHintName") or "").strip(),
                "partition_cell_size": _parse_decimal_str(_field_last(gd, "PartitionCellSize"), "PartitionCellSize", "GameData"),
                "player_kill_xp": dict(PORT_DEFINED["player_kill_xp_formula"]),
                "ranks": ranks,
                "schema_version": DATA_SCHEMA_VERSION,
                "skirmish_defaults": dict(PORT_DEFINED["skirmish_defaults"]),
                "timing": {"logic_ticks_per_second": 30},
                "veterancy": dict(PORT_DEFINED["unit_veterancy"]),
                "water_sets": dict(sorted(water_sets.items())),
                "weather": weather,
            },
            "input_defaults.data": input_defaults,
            "locomotors.data": {
                "locomotors": dict(sorted(locomotors.items())),
                "schema_version": DATA_SCHEMA_VERSION,
            },
            "objects.data": {
                "objects": dict(sorted(objects.items())),
                "schema_version": DATA_SCHEMA_VERSION,
            },
            "ocl.data": {
                "ocls": dict(sorted(ocls.items())),
                "schema_version": DATA_SCHEMA_VERSION,
            },
            "powers.data": {
                "powers": dict(sorted(powers.items())),
                "schedule_rules": dict(POWER_SCHEDULE_RULES),
                "schema_version": DATA_SCHEMA_VERSION,
                "targeting_rules": dict(POWER_TARGETING_RULES),
            },
            "sciences.data": {
                "schema_version": DATA_SCHEMA_VERSION,
                "sciences": dict(sorted(sciences.items())),
            },
            "strings_en.data": {
                "locale": "en",
                "schema_version": DATA_SCHEMA_VERSION,
                "strings": dict(sorted(strings_out.items())),
            },
            "upgrades.data": {
                "schema_version": DATA_SCHEMA_VERSION,
                "upgrades": dict(sorted(upgrades.items())),
            },
            "weapons.data": {
                "schema_version": DATA_SCHEMA_VERSION,
                "weapons": dict(sorted(weapons.items())),
            },
        }

        validate_data_tables(tables)
        return tables
    except DataTablesExportError:
        raise
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        InvalidOperation,
        OverflowError,
        RecursionError,
        ini_reader.IniParseError,
        W3dReadError,
    ) as exc:
        raise DataTablesExportError(f"failed building data tables: {exc}") from exc


# ---------------------------------------------------------------------------
# Strict cross-reference, completeness & trademark validator
# ---------------------------------------------------------------------------

def validate_data_tables(tables: Mapping[str, Mapping[str, object]]) -> None:
    """Validate all 15 `.data` tables, cross-references, input uniqueness, and trademarks."""
    if not isinstance(tables, Mapping):
        raise DataTablesExportError("tables must be a mapping")
    expected = set(DATA_TABLE_FILENAMES)
    actual = set(tables.keys())
    if actual != expected:
        raise DataTablesExportError(
            f"data table set mismatch: missing={sorted(expected - actual)}, extra={sorted(actual - expected)}"
        )
    for fname in DATA_TABLE_FILENAMES:
        _validate_data_filename(fname)
        tbl = tables[fname]
        if not isinstance(tbl, Mapping):
            raise DataTablesExportError(f"{fname}: table must be a mapping")
        sv = tbl.get("schema_version")
        if type(sv) is not int or sv != DATA_SCHEMA_VERSION:
            raise DataTablesExportError(f"{fname}: invalid schema_version {sv!r}")

    def _req_mapping(tbl_name: str, key: str) -> Mapping[str, Any]:
        sub = tables[tbl_name].get(key)
        if not isinstance(sub, Mapping):
            raise DataTablesExportError(f"{tbl_name}.{key}: expected mapping")
        return sub  # type: ignore[return-value]

    def _req_list(tbl_name: str, key: str) -> List[Any]:
        sub = tables[tbl_name].get(key)
        if not isinstance(sub, list):
            raise DataTablesExportError(f"{tbl_name}.{key}: expected list")
        return sub

    factions_tbl = tables["factions.data"]
    factions_map = _req_mapping("factions.data", "factions")
    mp_colors_list = _req_list("factions.data", "multiplayer_colors")
    money_choices_list = _req_list("factions.data", "starting_money_choices")
    campaigns_list = _req_list("factions.data", "campaigns")
    objects = _req_mapping("objects.data", "objects")
    weapons = _req_mapping("weapons.data", "weapons")
    armors = _req_mapping("armor.data", "armors")
    damage_types_list = _req_list("armor.data", "damage_types")
    if not all(isinstance(dt, str) and dt for dt in damage_types_list):
        raise DataTablesExportError("armor.data.damage_types: entries must be non-empty strings")
    damage_types = set(damage_types_list)
    if len(damage_types_list) != len(damage_types):
        raise DataTablesExportError("armor.data.damage_types: duplicate entries present")
    locomotors = _req_mapping("locomotors.data", "locomotors")
    upgrades = _req_mapping("upgrades.data", "upgrades")
    sciences = _req_mapping("sciences.data", "sciences")
    powers = _req_mapping("powers.data", "powers")
    ocls = _req_mapping("ocl.data", "ocls")
    fx_lists = _req_mapping("fx.data", "fx_lists")
    particle_systems = _req_mapping("fx.data", "particle_systems")
    dfx = _req_mapping("fx.data", "damage_fx")
    cmd_tbl = tables["commands.data"]
    buttons = _req_mapping("commands.data", "command_buttons")
    csets = _req_mapping("commands.data", "command_sets")
    cmd_overrides = _req_mapping("commands.data", "object_command_set_overrides")
    ai_factions = _req_mapping("ai_profiles.data", "factions")
    strings = _req_mapping("strings_en.data", "strings")
    input_actions = _req_mapping("input_defaults.data", "actions")
    ranks = _req_list("gamedata.data", "ranks")

    # Exact structural counts
    if len(factions_map) != 3:
        raise DataTablesExportError("expected 3 playable factions")
    if len(mp_colors_list) != 8:
        raise DataTablesExportError("expected 8 multiplayer colors")
    if len(money_choices_list) != 4:
        raise DataTablesExportError("expected 4 starting money choices")
    if len(campaigns_list) != 3:
        raise DataTablesExportError("expected 3 campaigns")
    if len(objects) != 92:
        raise DataTablesExportError(f"expected 92 objects, got {len(objects)}")
    if len(weapons) != 35:
        raise DataTablesExportError(f"expected 35 weapons, got {len(weapons)}")
    if len(armors) != 10 or len(damage_types) != 9:
        raise DataTablesExportError("expected 10 armors covering 9 damage types")
    if len(locomotors) != 7:
        raise DataTablesExportError(f"expected 7 locomotors, got {len(locomotors)}")
    if len(upgrades) != 14:
        raise DataTablesExportError(f"expected 14 upgrades, got {len(upgrades)}")
    if len(sciences) != 12:
        raise DataTablesExportError(f"expected 12 sciences, got {len(sciences)}")
    if len(powers) != 11:
        raise DataTablesExportError(f"expected 11 powers, got {len(powers)}")
    if len(ocls) != 4:
        raise DataTablesExportError(f"expected 4 OCLs, got {len(ocls)}")
    if len(fx_lists) != 12 or len(particle_systems) != 19:
        raise DataTablesExportError("expected 12 FXLists and 19 ParticleSystems")

    # Forbidden legacy key & trademark scan across ALL 15 tables (strict value scan on strings_en)
    for omit_k in OMITTED_LEGACY_STRING_KEYS:
        if omit_k in strings:
            raise DataTablesExportError(f"legacy trademark key {omit_k!r} must be omitted from strings_en.data")
    for fname in DATA_TABLE_FILENAMES:
        if fname == "strings_en.data":
            _scan_trademarks_in_obj(strings, "strings_en.data.strings", strict_values=True)
            outer = {k: v for k, v in tables[fname].items() if k != "strings"}
            _scan_trademarks_in_obj(outer, "strings_en.data", strict_values=True)
        else:
            _scan_trademarks_in_obj(tables[fname], fname)

    def _require_str_key(key: Optional[str], ctx: str) -> None:
        if key and key not in strings:
            raise DataTablesExportError(f"{ctx}: missing string key {key!r}")

    # Weapons cross-refs
    for wname, w in weapons.items():
        if w["damage_type"] not in damage_types:
            raise DataTablesExportError(f"Weapon {wname}: unknown damage_type {w['damage_type']!r}")
        pobj = w["projectile_object"]
        if pobj is not None and (not isinstance(pobj, str) or not pobj or pobj not in objects):
            raise DataTablesExportError(f"Weapon {wname}: unknown projectile_object {pobj!r}")
        if w["fire_fx"] and w["fire_fx"] not in fx_lists:
            raise DataTablesExportError(f"Weapon {wname}: unknown fire_fx {w['fire_fx']!r}")
        if w["detonation_fx"] and w["detonation_fx"] not in fx_lists:
            raise DataTablesExportError(f"Weapon {wname}: unknown detonation_fx {w['detonation_fx']!r}")

    # FX & DamageFX cross-refs
    for fname, fx in fx_lists.items():
        for ps_name in fx["particle_systems"]:
            if ps_name not in particle_systems:
                raise DataTablesExportError(f"FXList {fname}: unknown ParticleSystem {ps_name!r}")
    for fx_bucket in ("major_fx", "minor_fx"):
        bucket_map = dfx.get(fx_bucket)
        if not isinstance(bucket_map, Mapping):
            raise DataTablesExportError(f"DamageFX.{fx_bucket}: expected mapping")
        for dtype_k, fx_ref in bucket_map.items():
            if dtype_k not in damage_types:
                raise DataTablesExportError(f"DamageFX.{fx_bucket}: unknown damage_type {dtype_k!r}")
            if fx_ref not in fx_lists:
                raise DataTablesExportError(f"DamageFX.{fx_bucket}.{dtype_k}: unknown FXList {fx_ref!r}")

    # OCL cross-refs
    for oname, ocl in ocls.items():  # type: ignore[union-attr]
        for entry in ocl["entries"]:
            for target_obj in entry["object_names"]:
                if target_obj not in objects:
                    raise DataTablesExportError(f"OCL {oname}: unknown Object {target_obj!r}")

    # Objects cross-refs
    for oname, obj in objects.items():  # type: ignore[union-attr]
        if oname != "DefaultThingTemplate":
            _require_str_key(obj.get("display_key"), f"Object {oname}.display_key")
        for _slot, wname in obj["weapon_slots"].items():
            if wname not in weapons:
                raise DataTablesExportError(f"Object {oname}: unknown weapon {wname!r}")
        if obj["armor"] and obj["armor"] not in armors:
            raise DataTablesExportError(f"Object {oname}: unknown armor {obj['armor']!r}")
        if obj["locomotor"] and obj["locomotor"] not in locomotors:
            raise DataTablesExportError(f"Object {oname}: unknown locomotor {obj['locomotor']!r}")
        for pr in obj["prereqs"]:
            if pr not in objects:
                raise DataTablesExportError(f"Object {oname}: unknown prereq {pr!r}")
        if obj["command_set"] and obj["command_set"] not in csets:
            raise DataTablesExportError(f"Object {oname}: unknown command_set {obj['command_set']!r}")
        if obj["special_power"] and obj["special_power"] not in powers:
            raise DataTablesExportError(f"Object {oname}: unknown special_power {obj['special_power']!r}")
        if obj["death_fx"] and obj["death_fx"] not in fx_lists:
            raise DataTablesExportError(f"Object {oname}: unknown death_fx {obj['death_fx']!r}")
        if obj["death_ocl"] and obj["death_ocl"] not in ocls:
            raise DataTablesExportError(f"Object {oname}: unknown death_ocl {obj['death_ocl']!r}")

    # Upgrades cross-refs (all 14 bound & have effects)
    for uname, upg in upgrades.items():  # type: ignore[union-attr]
        if not upg.get("effect") or not upg["effect"].get("kind"):
            raise DataTablesExportError(f"Upgrade {uname}: missing effect")
        if upg["prereq"] and upg["prereq"] not in upgrades:
            raise DataTablesExportError(f"Upgrade {uname}: unknown prereq {upg['prereq']!r}")
        ps = upg["purchase_sites"]
        if not ps["buildings"]:
            raise DataTablesExportError(f"Upgrade {uname}: no purchasing buildings")
        if ps["button"] not in buttons:
            raise DataTablesExportError(f"Upgrade {uname}: unknown purchase button {ps['button']!r}")
        if buttons[ps["button"]].get("target_upgrade") != uname:
            raise DataTablesExportError(
                f"Upgrade {uname}: button {ps['button']!r} target_upgrade={buttons[ps['button']].get('target_upgrade')!r} mismatch"
            )
        for cs_name in ps["command_sets"]:
            if cs_name not in csets:
                raise DataTablesExportError(f"Upgrade {uname}: unknown purchase command_set {cs_name!r}")
        for b_name in ps["buildings"]:
            if b_name not in objects:
                raise DataTablesExportError(f"Upgrade {uname}: unknown purchase building {b_name!r}")
        _require_str_key(upg["display_key"], f"Upgrade {uname}.display_key")
        _require_str_key(upg["desc_key"], f"Upgrade {uname}.desc_key")

    # Sciences cross-refs (exact 9 grantable, each bound to power XOR passive)
    grantable_count = 0
    for sname, sci in sciences.items():
        if not sci.get("faction_side") or sci["faction_side"] not in factions_map:
            raise DataTablesExportError(f"Science {sname}: invalid faction_side {sci.get('faction_side')!r}")
        for pr_sci in sci.get("prereq_sciences") or []:
            if pr_sci not in sciences:
                raise DataTablesExportError(f"Science {sname}: unknown prereq_science {pr_sci!r}")
        is_grant = sci.get("is_grantable")
        if not isinstance(is_grant, bool):
            raise DataTablesExportError(f"Science {sname}: is_grantable must be bool, got {is_grant!r}")
        if is_grant:
            grantable_count += 1
            has_power = sci["mapped_power"] is not None
            has_passive = sci["passive_effect"] is not None
            if has_power == has_passive:
                raise DataTablesExportError(
                    f"Grantable science {sname} must bind to exactly one power or passive effect"
                )
            if has_power:
                mp = sci["mapped_power"]
                if mp not in powers:
                    raise DataTablesExportError(f"Science {sname}: unknown mapped_power {mp!r}")
                if powers[mp].get("required_science") != sname:
                    raise DataTablesExportError(
                        f"Science {sname}: mapped_power {mp!r} required_science={powers[mp].get('required_science')!r} mismatch"
                    )
        _require_str_key(sci["display_key"], f"Science {sname}.display_key")
        _require_str_key(sci["desc_key"], f"Science {sname}.desc_key")
    if grantable_count != 9:
        raise DataTablesExportError(f"expected 9 grantable sciences, got {grantable_count}")

    # Powers cross-refs & param integrity
    pp_errors = validate_power_params({pn: {"radius": pw["radius"]} for pn, pw in powers.items()})
    if pp_errors:
        raise DataTablesExportError(f"power_params validation failed: {pp_errors}")
    for pname, pw in powers.items():
        if _dump_json(pw.get("power_params"), f"{pname}.power_params") != _dump_json(POWER_EFFECT_PARAMS[pname], f"spec.{pname}.power_params"):
            raise DataTablesExportError(f"Power {pname}: power_params diverges from canonical spec")
        rs = pw["required_science"]
        if rs is not None:
            if not isinstance(rs, str) or not rs or rs not in sciences:
                raise DataTablesExportError(f"Power {pname}: unknown required_science {rs!r}")
            if sciences[rs].get("mapped_power") != pname:
                raise DataTablesExportError(
                    f"Power {pname}: required_science {rs!r} mapped_power={sciences[rs].get('mapped_power')!r} mismatch"
                )
        if not rs and not pw["provider_building"]:
            raise DataTablesExportError(f"Superweapon power {pname}: missing provider_building")
        if pw["provider_building"] and pw["provider_building"] not in objects:
            raise DataTablesExportError(f"Power {pname}: unknown provider_building {pw['provider_building']!r}")
        pp = pw["power_params"]
        if pp.get("handler") == "spawn_ocl" and pp.get("ocl") not in ocls:
            raise DataTablesExportError(f"Power {pname}: unknown OCL {pp.get('ocl')!r}")
        _require_str_key(pw["display_key"], f"Power {pname}.display_key")
        _require_str_key(pw["desc_key"], f"Power {pname}.desc_key")

    # Commands cross-refs
    for bname, btn in buttons.items():  # type: ignore[union-attr]
        raw_cmd = str(btn.get("command") or "").strip()
        if raw_cmd not in UI_COMMAND_KIND_MAP or btn.get("ui_kind") != UI_COMMAND_KIND_MAP[raw_cmd]:
            raise DataTablesExportError(
                f"CommandButton {bname}: ui_kind {btn.get('ui_kind')!r} != mapped {UI_COMMAND_KIND_MAP.get(raw_cmd)!r} for {raw_cmd!r}"
            )
        if btn["target_object"] and btn["target_object"] not in objects:
            raise DataTablesExportError(f"CommandButton {bname}: unknown target_object {btn['target_object']!r}")
        if btn["target_upgrade"] and btn["target_upgrade"] not in upgrades:
            raise DataTablesExportError(f"CommandButton {bname}: unknown target_upgrade {btn['target_upgrade']!r}")
        if btn["target_science"] and btn["target_science"] not in sciences:
            raise DataTablesExportError(f"CommandButton {bname}: unknown target_science {btn['target_science']!r}")
        if btn["target_special_power"] and btn["target_special_power"] not in powers:
            raise DataTablesExportError(f"CommandButton {bname}: unknown target_special_power {btn['target_special_power']!r}")
        _require_str_key(btn.get("text_label_key"), f"CommandButton {bname}.text_label_key")
        _require_str_key(btn.get("desc_label_key"), f"CommandButton {bname}.desc_label_key")
    for cname, slots in csets.items():  # type: ignore[union-attr]
        if len(slots) > MAX_COMMAND_CARD_SLOTS:
            raise DataTablesExportError(f"CommandSet {cname}: exceeds {MAX_COMMAND_CARD_SLOTS} slots")
        if len(set(slots)) != len(slots):
            raise DataTablesExportError(f"CommandSet {cname}: duplicate button entries")
        for bname in slots:
            if bname not in buttons:
                raise DataTablesExportError(f"CommandSet {cname}: unknown button {bname!r}")
    for ov_obj, ov_cs in cmd_overrides.items():
        if ov_obj not in objects:
            raise DataTablesExportError(f"command_set override references unknown object {ov_obj!r}")
        if ov_cs not in csets:
            raise DataTablesExportError(f"command_set override for {ov_obj!r} references unknown set {ov_cs!r}")

    # Factions, money choices, colors, campaigns, ranks cross-refs & string keys
    valid_money_vals: set[int] = set()
    default_money_vals: List[int] = []
    for mchoice in money_choices_list:
        if not isinstance(mchoice, Mapping):
            raise DataTablesExportError("factions.data.starting_money_choices: entry must be mapping")
        mv = mchoice.get("value")
        md = mchoice.get("default")
        if type(mv) is not int or mv < 0:
            raise DataTablesExportError(f"factions.data.starting_money_choices: invalid value {mv!r}")
        if not isinstance(md, bool):
            raise DataTablesExportError(f"factions.data.starting_money_choices: default must be bool, got {md!r}")
        if mv in valid_money_vals:
            raise DataTablesExportError(f"factions.data.starting_money_choices: duplicate value {mv}")
        valid_money_vals.add(mv)
        if md:
            default_money_vals.append(mv)
    if len(default_money_vals) != 1:
        raise DataTablesExportError(f"factions.data: expected exactly 1 default starting money choice, got {len(default_money_vals)}")
    dsm = factions_tbl.get("default_starting_money")
    if type(dsm) is not int or dsm != default_money_vals[0]:
        raise DataTablesExportError(
            f"factions.data: default_starting_money {dsm!r} != default choice {default_money_vals[0]!r}"
        )
    valid_templates: set[str] = set()
    for side, f in factions_map.items():
        valid_templates.add(str(f["template_name"]))
        _require_str_key(f["display_key"], f"Faction {side}.display_key")
        _require_str_key(f["desc_key"], f"Faction {side}.desc_key")
        for obj_field in ("starting_building", "starting_unit", "harvester", "base_defense", "beacon", "superweapon_building"):
            oval = f.get(obj_field)
            if not oval or oval not in objects:
                raise DataTablesExportError(f"Faction {side}.{obj_field}: unknown object {oval!r}")
        if not f.get("superweapon_power") or f["superweapon_power"] not in powers:
            raise DataTablesExportError(f"Faction {side}.superweapon_power: unknown power {f.get('superweapon_power')!r}")
        for isci in f["intrinsic_sciences"]:
            if isci not in sciences:
                raise DataTablesExportError(f"Faction {side}: unknown intrinsic science {isci!r}")
        for gs in f["grantable_sciences"]:
            if gs not in sciences:
                raise DataTablesExportError(f"Faction {side}: unknown grantable science {gs!r}")
    for c in mp_colors_list:
        _require_str_key(c["tooltip_key"], f"Color {c['name']}.tooltip_key")
    seen_camp_ids: set[str] = set()
    for camp in campaigns_list:
        cid = str(camp["id"])
        if cid.lower() in seen_camp_ids:
            raise DataTablesExportError(f"factions.data: duplicate campaign id {cid!r}")
        seen_camp_ids.add(cid.lower())
        if camp["player_faction"] not in valid_templates:
            raise DataTablesExportError(f"Campaign {cid}: unknown player_faction {camp['player_faction']!r}")
        _require_str_key(camp["name_key"], f"Campaign {cid}.name_key")
        seen_mids: set[str] = set()
        for m in camp["missions"]:
            mid = str(m["id"])
            if mid.lower() in seen_mids:
                raise DataTablesExportError(f"Campaign {cid}: duplicate mission id {mid!r}")
            seen_mids.add(mid.lower())
            map_id = m.get("map_id")
            if not isinstance(map_id, str) or not _MAP_ID_RE.fullmatch(map_id) or map_id.lower() in RESERVED_DEVICE_STEMS:
                raise DataTablesExportError(f"Campaign {cid}.{mid}: invalid map_id {map_id!r}")
            _require_str_key(m["location_key"], f"Campaign {cid}.{mid}.location_key")
            _require_str_key(m["name_key"], f"Campaign {cid}.{mid}.name_key")
            _require_str_key(m["objective_key"], f"Campaign {cid}.{mid}.objective_key")
            for ukey in m.get("unit_name_keys") or []:
                _require_str_key(ukey, f"Campaign {cid}.{mid}.unit_name_keys")
    if not ranks:
        raise DataTablesExportError("gamedata.data.ranks must not be empty")
    prev_skill = -1
    for expected_lvl, r in enumerate(ranks, start=1):
        lvl = r.get("level")
        sk = r.get("skill_points_needed")
        spg = r.get("science_points_granted")
        if type(lvl) is not int or lvl != expected_lvl:
            raise DataTablesExportError(f"gamedata.data.ranks: expected consecutive level {expected_lvl}, got {lvl!r}")
        if type(sk) is not int or sk < prev_skill:
            raise DataTablesExportError(f"gamedata.data.ranks: non-monotonic skill_points_needed {sk!r} at level {lvl}")
        if type(spg) is not int or spg < 0:
            raise DataTablesExportError(f"gamedata.data.ranks: invalid science_points_granted {spg!r} at level {lvl}")
        prev_skill = sk
        _require_str_key(r["rank_name_key"], f"Rank {lvl}.rank_name_key")

    # AI profiles cross-refs
    if set(ai_factions.keys()) != set(factions_map.keys()):
        raise DataTablesExportError(
            f"ai_profiles.data.factions {sorted(ai_factions.keys())} != factions.data.factions {sorted(factions_map.keys())}"
        )
    for side, ai in ai_factions.items():
        for bentry in ai["build_list"]:
            if bentry["structure"] not in objects:
                raise DataTablesExportError(f"AI {side}: unknown build_list structure {bentry['structure']!r}")
        if ai["base_defense_structure"] not in objects:
            raise DataTablesExportError(f"AI {side}: unknown base_defense_structure {ai['base_defense_structure']!r}")
        if ai["supply_building"] not in objects:
            raise DataTablesExportError(f"AI {side}: unknown supply_building {ai['supply_building']!r}")
        if ai["superweapon"] not in powers:
            raise DataTablesExportError(f"AI {side}: unknown superweapon {ai['superweapon']!r}")
        for gp in ai["general_powers"]:
            if gp not in powers:
                raise DataTablesExportError(f"AI {side}: unknown general_power {gp!r}")
        for sc in ai["skill_set"]:
            if sc not in sciences:
                raise DataTablesExportError(f"AI {side}: unknown skill_set science {sc!r}")
        for up in ai["upgrade_priorities"]:
            if up not in upgrades:
                raise DataTablesExportError(f"AI {side}: unknown upgrade priority {up!r}")
        for team in ai["teams"]:
            if team["prereq_obj"] not in objects:
                raise DataTablesExportError(f"AI {side} team {team['key']}: unknown prereq_obj {team['prereq_obj']!r}")
            for uentry in team["units"]:
                if uentry["template"] not in objects:
                    raise DataTablesExportError(f"AI {side} team {team['key']}: unknown unit {uentry['template']!r}")

    # Input defaults pairwise uniqueness (canonicalize multi-modifier ordering)
    seen_bindings: Dict[Tuple[str, str], str] = {}
    for action_name, bindings in input_actions.items():
        if not bindings:
            raise DataTablesExportError(f"input action {action_name!r} has zero bindings")
        for b in bindings:
            combo = (str(b["key"]).strip().upper(), _canonical_mods(str(b["mods"])))
            if combo in seen_bindings:
                raise DataTablesExportError(
                    f"duplicate input binding {combo} on {seen_bindings[combo]!r} and {action_name!r}"
                )
            seen_bindings[combo] = action_name


# ---------------------------------------------------------------------------
# Entry point: build + validate + serialize ALL in memory, then write
# ---------------------------------------------------------------------------

def _table_entry_count(fname: str, table: Mapping[str, object]) -> int:
    key_map = {
        "ai_profiles.data": "factions",
        "armor.data": "armors",
        "commands.data": "command_buttons",
        "factions.data": "factions",
        "fx.data": "fx_lists",
        "gamedata.data": "ranks",
        "input_defaults.data": "actions",
        "locomotors.data": "locomotors",
        "objects.data": "objects",
        "ocl.data": "ocls",
        "powers.data": "powers",
        "sciences.data": "sciences",
        "strings_en.data": "strings",
        "upgrades.data": "upgrades",
        "weapons.data": "weapons",
    }
    sub = table.get(key_map[fname])
    return len(sub) if isinstance(sub, (dict, list)) else 0


def export_data_tables(
    data_out: Path,
    *,
    w3d_dir: Optional[Path] = None,
    ini_files: Optional[Mapping[str, str]] = None,
    strings_map: Optional[Mapping[str, str]] = None,
) -> Dict[str, object]:
    """Build, validate, serialize, and write all 15 `.data` tables deterministically."""
    try:
        if data_out is None or not isinstance(data_out, (str, os.PathLike)):
            raise DataTablesExportError(f"invalid or empty data_out path {data_out!r}")
        raw_out = os.fspath(data_out)
        if not isinstance(raw_out, str) or not raw_out.strip() or "\x00" in raw_out:
            raise DataTablesExportError(f"invalid or empty data_out path {data_out!r}")
        out_dir = Path(raw_out)
        _reject_symlink_or_junction(out_dir, "data_out")
    except DataTablesExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise DataTablesExportError(f"invalid data_out path {data_out!r}: {exc}") from exc

    tables = build_all_data_tables(
        w3d_dir=w3d_dir,
        ini_files=ini_files,
        strings_map=strings_map,
    )

    # Serialize ALL 15 payloads in memory before staging any file on disk (zero partial outputs).
    serialized: List[Tuple[str, bytes, int]] = []
    for fname in DATA_TABLE_FILENAMES:
        raw = _dump_json(tables[fname], fname)
        serialized.append((fname, raw, _table_entry_count(fname, tables[fname])))

    _write_staged_files(out_dir, serialized)

    manifest_files: Dict[str, Dict[str, object]] = {}
    for fname, raw, count in serialized:
        manifest_files[fname] = {
            "bytes": len(raw),
            "entry_count": count,
            "sha256": hashlib.sha256(raw).hexdigest(),
        }

    return {
        "files": manifest_files,
        "files_count": len(manifest_files),
    }
