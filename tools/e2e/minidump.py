#!/usr/bin/env python3
"""Pure-Python Windows MDMP minidump parser and optional DWARF symbolizer.

Parses ExceptionStream (6), ModuleListStream (4), and ThreadListStream (3)
from x86 CrashMZ-*.dmp files produced by LiberatedCommander, scans the
crashing thread stack for return addresses inside liberatedcommander.exe, and
optionally resolves them to function @ file:line via i686-w64-mingw32-addr2line
inside org.freedesktop.Sdk//26.08.
"""

from __future__ import annotations

import argparse
import json
import struct
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_EXE = REPO_ROOT / "build" / "mingw-w64-i686" / "GeneralsMD" / "liberatedcommander.exe"
DEFAULT_DEBUG = REPO_ROOT / "build" / "mingw-w64-i686" / "GeneralsMD" / "liberatedcommander.exe.debug"

MINIDUMP_SIGNATURE = b"MDMP"
STREAM_THREAD_LIST = 3
STREAM_MODULE_LIST = 4
STREAM_MEMORY_LIST = 5
STREAM_EXCEPTION = 6

EXCEPTION_NAMES = {
    0xC0000005: "EXCEPTION_ACCESS_VIOLATION",
    0xC000001D: "EXCEPTION_ILLEGAL_INSTRUCTION",
    0xC000008C: "EXCEPTION_ARRAY_BOUNDS_EXCEEDED",
    0xC000008E: "EXCEPTION_FLT_DIVIDE_BY_ZERO",
    0xC0000090: "EXCEPTION_FLT_INVALID_OPERATION",
    0xC0000094: "EXCEPTION_INT_DIVIDE_BY_ZERO",
    0xC0000095: "EXCEPTION_INT_OVERFLOW",
    0xC00000FD: "EXCEPTION_STACK_OVERFLOW",
    0x80000003: "EXCEPTION_BREAKPOINT",
    0x40000015: "STATUS_FATAL_APP_EXIT",
}


def get_pe_image_base(exe_path: Path) -> int:
    """Read preferred ImageBase from a PE32 executable."""
    if not exe_path.is_file():
        return 0x00400000
    data = exe_path.read_bytes()
    if len(data) < 0x40 or data[:2] != b"MZ":
        return 0x00400000
    pe_off = struct.unpack_from("<I", data, 0x3C)[0]
    if pe_off + 0x38 > len(data) or data[pe_off : pe_off + 4] != b"PE\x00\x00":
        return 0x00400000
    opt_off = pe_off + 24
    magic = struct.unpack_from("<H", data, opt_off)[0]
    if magic == 0x010B:  # PE32
        return struct.unpack_from("<I", data, opt_off + 28)[0]
    if magic == 0x020B:  # PE32+
        return struct.unpack_from("<Q", data, opt_off + 24)[0]
    return 0x00400000


def _read_minidump_string(data: bytes, rva: int) -> str:
    if rva <= 0 or rva + 4 > len(data):
        return ""
    length = struct.unpack_from("<I", data, rva)[0]
    start = rva + 4
    end = min(len(data), start + length)
    return data[start:end].decode("utf-16-le", errors="ignore").rstrip("\x00")


def _parse_modules(data: bytes, rva: int) -> List[Dict[str, Any]]:
    modules: List[Dict[str, Any]] = []
    if rva + 4 > len(data):
        return modules
    count = struct.unpack_from("<I", data, rva)[0]
    off = rva + 4
    # sizeof(MINIDUMP_MODULE) == 108 bytes
    for _ in range(count):
        if off + 108 > len(data):
            break
        base_of_image, size_of_image, _checksum, _ts, name_rva = struct.unpack_from("<QIIII", data, off)
        name = _read_minidump_string(data, name_rva)
        modules.append({
            "name": name,
            "basename": name.replace("\\", "/").rsplit("/", 1)[-1],
            "base": base_of_image,
            "size": size_of_image,
        })
        off += 108
    return modules


def _parse_exception(data: bytes, rva: int) -> Dict[str, Any]:
    if rva + 168 > len(data):
        return {}
    thread_id, _align = struct.unpack_from("<II", data, rva)
    rec_off = rva + 8
    code, flags, _rec, addr, num_params, _unused = struct.unpack_from("<IIQQII", data, rec_off)
    params = []
    for i in range(min(num_params, 15)):
        params.append(struct.unpack_from("<Q", data, rec_off + 32 + i * 8)[0])
    ctx_size, ctx_rva = struct.unpack_from("<II", data, rec_off + 152)
    return {
        "thread_id": thread_id,
        "code": code,
        "code_hex": f"0x{code:08X}",
        "code_name": EXCEPTION_NAMES.get(code, "UNKNOWN"),
        "flags": flags,
        "address": addr,
        "address_hex": f"0x{addr:08X}",
        "params": params,
        "params_hex": [f"0x{p:X}" for p in params],
        "context_size": ctx_size,
        "context_rva": ctx_rva,
    }


def _parse_x86_context(data: bytes, rva: int, size: int) -> Dict[str, int]:
    """Extract EIP, ESP, EBP from x86 CONTEXT structure (716 bytes)."""
    if rva <= 0 or size < 0xD0 or rva + 0xD0 > len(data):
        return {}
    # Standard Windows x86 CONTEXT offsets:
    # Edi=0x9C, Esi=0xA0, Ebx=0xA4, Edx=0xA8, Ecx=0xAC, Eax=0xB0
    # Ebp=0xB4, Eip=0xB8, SegCs=0xBC, EFlags=0xC0, Esp=0xC4, SegSs=0xC8
    ebp, eip, _cs, _eflags, esp = struct.unpack_from("<IIIII", data, rva + 0xB4)
    return {"eip": eip, "esp": esp, "ebp": ebp}


def _find_thread_stack(data: bytes, rva: int, target_tid: int) -> Tuple[Optional[int], bytes, Dict[str, int]]:
    if rva + 4 > len(data):
        return None, b"", {}
    count = struct.unpack_from("<I", data, rva)[0]
    off = rva + 4
    # sizeof(MINIDUMP_THREAD) == 48 bytes
    for _ in range(count):
        if off + 48 > len(data):
            break
        tid, _sc, _pc, _prio, _teb = struct.unpack_from("<IIIIQ", data, off)
        stack_start, stack_size, stack_rva = struct.unpack_from("<QII", data, off + 24)
        ctx_size, ctx_rva = struct.unpack_from("<II", data, off + 40)
        if tid == target_tid:
            mem = b""
            if stack_rva > 0 and stack_size > 0 and stack_rva + stack_size <= len(data):
                mem = data[stack_rva : stack_rva + stack_size]
            ctx = _parse_x86_context(data, ctx_rva, ctx_size)
            return stack_start, mem, ctx
        off += 48
    return None, b"", {}


def _find_memory_range(data: bytes, rva: int, target_addr: int, length: int = 4096) -> Tuple[Optional[int], bytes]:
    if rva <= 0 or rva + 4 > len(data):
        return None, b""
    count = struct.unpack_from("<I", data, rva)[0]
    off = rva + 4
    for _ in range(count):
        if off + 16 > len(data):
            break
        start, sz, mrva = struct.unpack_from("<QII", data, off)
        if start <= target_addr < start + sz and mrva + sz <= len(data):
            rel = target_addr - start
            take = min(length, sz - rel)
            return target_addr, data[mrva + rel : mrva + rel + take]
        off += 16
    return None, b""


def _find_module_for_addr(modules: List[Dict[str, Any]], addr: int) -> Optional[Dict[str, Any]]:
    for m in modules:
        if m["base"] <= addr < m["base"] + m["size"]:
            return m
    return None


def symbolize_addresses(
    addrs: List[int],
    debug_file: Path = DEFAULT_DEBUG,
) -> List[Dict[str, Any]]:
    if not addrs or not debug_file.is_file():
        return []
    hex_args = [f"0x{a:08X}" for a in addrs]
    cmd = [
        "flatpak",
        "run",
        "--command=bash",
        f"--filesystem={REPO_ROOT}",
        "org.freedesktop.Sdk//26.08",
        "-lc",
        f'/usr/lib/sdk/mingw-w64/bin/i686-w64-mingw32-addr2line -e "{debug_file}" -f -C -i '
        + " ".join(hex_args),
    ]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return [{"addr": f"0x{a:08X}", "error": str(exc)} for a in addrs]
    if proc.returncode != 0:
        return [{"addr": f"0x{a:08X}", "error": proc.stderr.strip() or f"rc={proc.returncode}"} for a in addrs]

    # addr2line with -f prints pairs of lines (function, file:line).
    # With -i, inlined frames may yield extra pairs per address; use a marker approach.
    resolved: List[Dict[str, Any]] = []
    # Re-run per-batch without ambiguity by calling with -a -f -C -i.
    cmd_a = [
        "flatpak",
        "run",
        "--command=bash",
        f"--filesystem={REPO_ROOT}",
        "org.freedesktop.Sdk//26.08",
        "-lc",
        f'/usr/lib/sdk/mingw-w64/bin/i686-w64-mingw32-addr2line -a -e "{debug_file}" -f -C -i '
        + " ".join(hex_args),
    ]
    proc2 = subprocess.run(cmd_a, capture_output=True, text=True, timeout=30)
    lines = [ln.strip() for ln in proc2.stdout.splitlines() if ln.strip()]
    cur_addr: Optional[str] = None
    cur_frames: List[str] = []
    i = 0
    while i < len(lines):
        ln = lines[i]
        if ln.startswith("0x") and len(ln) <= 18 and all(c in "0123456789abcdefABCDEFx" for c in ln):
            if cur_addr is not None:
                resolved.append({"addr": cur_addr, "frames": cur_frames})
            cur_addr = ln
            cur_frames = []
            i += 1
            continue
        func = ln
        loc = lines[i + 1] if i + 1 < len(lines) else "??:?"
        cur_frames.append(f"{func} @ {loc}")
        i += 2
    if cur_addr is not None:
        resolved.append({"addr": cur_addr, "frames": cur_frames})
    return resolved


def analyze_minidump(
    dmp_path: Path,
    symbolize: bool = True,
    exe_path: Path = DEFAULT_EXE,
    debug_file: Path = DEFAULT_DEBUG,
    max_frames: int = 16,
) -> Dict[str, Any]:
    dmp_path = Path(dmp_path)
    data = dmp_path.read_bytes()
    if len(data) < 32 or data[:4] != MINIDUMP_SIGNATURE:
        raise ValueError(f"Not a valid Windows MDMP minidump: {dmp_path}")

    _sig, _ver, num_streams, stream_dir_rva, _checksum, timestamp, _flags = struct.unpack_from(
        "<4sIIIIII", data, 0
    )
    streams: Dict[int, Tuple[int, int]] = {}
    for i in range(num_streams):
        off = stream_dir_rva + i * 12
        if off + 12 > len(data):
            break
        stype, dsize, rva = struct.unpack_from("<III", data, off)
        streams[stype] = (dsize, rva)

    modules = _parse_modules(data, streams[STREAM_MODULE_LIST][1]) if STREAM_MODULE_LIST in streams else []
    exc = _parse_exception(data, streams[STREAM_EXCEPTION][1]) if STREAM_EXCEPTION in streams else {}

    target_mod = None
    for m in modules:
        if m["basename"].lower() == "liberatedcommander.exe":
            target_mod = m
            break

    pe_image_base = get_pe_image_base(exe_path)
    stack_mem = b""
    stack_start = None
    ctx: Dict[str, int] = {}

    if exc:
        if exc.get("context_rva") and exc.get("context_size"):
            ctx = _parse_x86_context(data, exc["context_rva"], exc["context_size"])
        if STREAM_THREAD_LIST in streams:
            stack_start, stack_mem, tctx = _find_thread_stack(
                data, streams[STREAM_THREAD_LIST][1], exc["thread_id"]
            )
            if not ctx:
                ctx = tctx
        if not stack_mem and ctx.get("esp") and STREAM_MEMORY_LIST in streams:
            stack_start, stack_mem = _find_memory_range(
                data, streams[STREAM_MEMORY_LIST][1], ctx["esp"], 8192
            )

    raw_frames: List[Dict[str, Any]] = []
    seen_addrs = set()

    def add_candidate(rt_addr: int, source: str) -> None:
        if len(raw_frames) >= max_frames or rt_addr in seen_addrs:
            return
        if target_mod and target_mod["base"] <= rt_addr < target_mod["base"] + target_mod["size"]:
            seen_addrs.add(rt_addr)
            link_addr = (rt_addr - target_mod["base"]) + pe_image_base
            raw_frames.append({
                "runtime_addr": f"0x{rt_addr:08X}",
                "link_addr": link_addr,
                "link_addr_hex": f"0x{link_addr:08X}",
                "module": target_mod["basename"],
                "source": source,
            })

    exc_addr = exc.get("address", 0)
    exc_mod = _find_module_for_addr(modules, exc_addr) if exc_addr else None
    if exc_addr:
        add_candidate(exc_addr, "exception")
    if ctx.get("eip"):
        add_candidate(ctx["eip"], "eip")

    # Scan crashing thread stack starting from ESP for return addresses in liberatedcommander.exe
    if stack_mem and target_mod:
        scan_off = 0
        if stack_start is not None and ctx.get("esp") and stack_start <= ctx["esp"] < stack_start + len(stack_mem):
            scan_off = ctx["esp"] - stack_start
        for off in range(scan_off, len(stack_mem) - 3, 4):
            val = struct.unpack_from("<I", stack_mem, off)[0]
            if target_mod["base"] <= val < target_mod["base"] + target_mod["size"]:
                add_candidate(val, f"stack+0x{off - scan_off:X}")
                if len(raw_frames) >= max_frames:
                    break

    symbols: List[Dict[str, Any]] = []
    if symbolize and raw_frames:
        symbols = symbolize_addresses([f["link_addr"] for f in raw_frames], debug_file=debug_file)
        sym_map = {s["addr"].lower(): s.get("frames", []) for s in symbols if "addr" in s}
        for f in raw_frames:
            f["symbols"] = sym_map.get(f["link_addr_hex"].lower(), [])

    return {
        "dump_path": str(dmp_path),
        "timestamp": timestamp,
        "exception": exc,
        "exception_module": exc_mod["basename"] if exc_mod else None,
        "target_module": target_mod,
        "pe_image_base": f"0x{pe_image_base:08X}",
        "context": {k: f"0x{v:08X}" for k, v in ctx.items()},
        "stack_start": f"0x{stack_start:08X}" if stack_start is not None else None,
        "stack_bytes": len(stack_mem),
        "frames": raw_frames,
    }


def format_report(info: Dict[str, Any]) -> str:
    lines = [f"Minidump: {info['dump_path']}"]
    exc = info.get("exception") or {}
    if exc:
        mod_str = f" ({info['exception_module']})" if info.get("exception_module") else ""
        lines.append(
            f"  Exception: {exc.get('code_hex')} {exc.get('code_name')} at "
            f"{exc.get('address_hex')}{mod_str} (tid={exc.get('thread_id')}, params={exc.get('params_hex')})"
        )
    if info.get("context"):
        lines.append(f"  Context:   {info['context']}")
    tm = info.get("target_module")
    if tm:
        lines.append(f"  Module:    {tm['basename']} base=0x{tm['base']:08X} size=0x{tm['size']:X} (PE base={info['pe_image_base']})")
    lines.append(f"  Frames ({len(info.get('frames', []))}):")
    for idx, f in enumerate(info.get("frames", [])):
        syms = f.get("symbols") or []
        if syms:
            lines.append(f"    [{idx:02d}] {f['runtime_addr']} ({f['link_addr_hex']}, {f['source']}): {syms[0]}")
            for extra in syms[1:]:
                lines.append(f"         inlined: {extra}")
        else:
            lines.append(f"    [{idx:02d}] {f['runtime_addr']} ({f['link_addr_hex']}, {f['source']})")
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser(description="Analyze and symbolize Windows MDMP minidump.")
    ap.add_argument("dump", type=Path, help="Path to CrashMZ-*.dmp")
    ap.add_argument("--no-symbolize", action="store_true")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--max-frames", type=int, default=16)
    args = ap.parse_args()

    info = analyze_minidump(args.dump, symbolize=not args.no_symbolize, max_frames=args.max_frames)
    if args.json:
        print(json.dumps(info, indent=2))
    else:
        print(format_report(info))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
