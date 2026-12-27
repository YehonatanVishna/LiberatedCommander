#!/usr/bin/env python3
"""Reusable live Flatpak/Proton E2E test harness for OpenCommand: Vanguard."""

from __future__ import annotations

import json
import math
import shutil
import struct
import subprocess
import time
import zlib
from pathlib import Path
from typing import Any, Dict, List, Optional, Set, Tuple

from tools.e2e import minidump, wnd_coords

REPO_ROOT = Path(__file__).resolve().parents[2]
APP_ID = "io.github.yehonatanvishna.OpenCommandVanguard"
DATA_DIR = (
    Path.home()
    / ".var"
    / "app"
    / APP_ID
    / "data"
    / "proton"
    / "pfx"
    / "drive_c"
    / "users"
    / "steamuser"
    / "Documents"
    / "OpenCommand Vanguard Data"
)
CRASH_DIR = DATA_DIR / "CrashDumps"
REPLAY_DIR = DATA_DIR / "Replays"
SAVE_DIR = DATA_DIR / "Save"

E2E_BUILD_DIR = REPO_ROOT / "build" / "e2e"
DRIVER_SRC = REPO_ROOT / "tools" / "e2e" / "win32_driver.c"
DRIVER_EXE = E2E_BUILD_DIR / "win32_driver.exe"
SCREENSHOT_DIR = E2E_BUILD_DIR / "screenshots"

# Common Win32 virtual key codes
VK_ESCAPE = 0x1B
VK_RETURN = 0x0D
VK_SPACE = 0x20
VK_H = 0x48


def ensure_driver_built() -> Path:
    E2E_BUILD_DIR.mkdir(parents=True, exist_ok=True)
    if DRIVER_EXE.is_file() and DRIVER_EXE.stat().st_mtime >= DRIVER_SRC.stat().st_mtime:
        return DRIVER_EXE
    cmd = [
        "flatpak",
        "run",
        "--command=bash",
        f"--filesystem={REPO_ROOT}",
        "org.freedesktop.Sdk//26.08",
        "-lc",
        'export PATH="/usr/lib/sdk/mingw-w64/bin:$PATH" && '
        f'i686-w64-mingw32-gcc -O2 -Wall -o "{DRIVER_EXE}" "{DRIVER_SRC}" -luser32 -lkernel32 -lpsapi',
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    if proc.returncode != 0:
        raise RuntimeError(f"Failed to compile win32_driver.exe:\n{proc.stdout}\n{proc.stderr}")
    return DRIVER_EXE


def kill_game() -> None:
    subprocess.run(["flatpak", "kill", APP_ID], capture_output=True, text=True, timeout=15)
    time.sleep(0.5)


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def load_png_rgb(path: Path) -> Tuple[int, int, bytes]:
    """Pure-Python 8-bit PNG decoder returning (width, height, rgb_bytes)."""
    raw = Path(path).read_bytes()
    if raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"Not a PNG file: {path}")
    pos = 8
    width = height = bit_depth = color_type = 0
    idat_parts: List[bytes] = []
    while pos + 8 <= len(raw):
        length = struct.unpack_from(">I", raw, pos)[0]
        ctype = raw[pos + 4 : pos + 8]
        cdata = raw[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _comp, _flt, interlace = struct.unpack(">IIBBBBB", cdata)
            if bit_depth != 8 or interlace != 0:
                raise ValueError(f"Unsupported PNG format (depth={bit_depth}, interlace={interlace}): {path}")
        elif ctype == b"IDAT":
            idat_parts.append(cdata)
        elif ctype == b"IEND":
            break

    if color_type == 2:
        bpp = 3
    elif color_type == 6:
        bpp = 4
    elif color_type == 0:
        bpp = 1
    else:
        raise ValueError(f"Unsupported PNG color_type={color_type}: {path}")

    decompressed = zlib.decompress(b"".join(idat_parts))
    stride = width * bpp
    out = bytearray(width * height * 3)
    prev = bytearray(stride)
    cur = bytearray(stride)
    dpos = 0
    opos = 0

    for _y in range(height):
        flt = decompressed[dpos]
        dpos += 1
        row = decompressed[dpos : dpos + stride]
        dpos += stride
        if flt == 0:
            cur[:] = row
        elif flt == 1:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                cur[i] = (row[i] + left) & 0xFF
        elif flt == 2:
            for i in range(stride):
                cur[i] = (row[i] + prev[i]) & 0xFF
        elif flt == 3:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                cur[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif flt == 4:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                up = prev[i]
                ul = prev[i - bpp] if i >= bpp else 0
                cur[i] = (row[i] + _paeth(left, up, ul)) & 0xFF
        else:
            raise ValueError(f"Unknown PNG filter {flt}")

        if bpp == 3:
            out[opos : opos + stride] = cur
            opos += stride
        elif bpp == 4:
            for x in range(0, stride, 4):
                out[opos] = cur[x]
                out[opos + 1] = cur[x + 1]
                out[opos + 2] = cur[x + 2]
                opos += 3
        else:
            for x in range(stride):
                v = cur[x]
                out[opos] = v
                out[opos + 1] = v
                out[opos + 2] = v
                opos += 3
        prev, cur = cur, prev

    return width, height, bytes(out)


def png_size(path: Path) -> Tuple[int, int]:
    """Read width/height from a PNG IHDR header without decoding pixels."""
    raw = Path(path).read_bytes()[:24]
    if len(raw) < 24 or raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"Not a PNG file: {path}")
    return struct.unpack(">II", raw[16:24])


def client_rect_to_screenshot_rect(
    screenshot_path: Path,
    client_w: int,
    client_h: int,
    rect: Tuple[int, int, int, int],
) -> Tuple[int, int, int, int]:
    """Map a Win32 client-space rect (x0,y0,x1,y1) into active-window screenshot pixels."""
    w, h = png_size(screenshot_path)
    scale = h / float(client_h or 720)
    if abs(w - client_w * scale) > max(8, w * 0.08):
        # Fallback if the capture is a cropped client image rather than a centered window
        scale = min(w / float(client_w or 800), h / float(client_h or 600))
    ox = (w - client_w * scale) / 2.0
    oy = (h - client_h * scale) / 2.0
    x0, y0, x1, y1 = rect
    return (
        max(0, int(round(ox + x0 * scale))),
        max(0, int(round(oy + y0 * scale))),
        min(w, int(round(ox + x1 * scale))),
        min(h, int(round(oy + y1 * scale))),
    )


def image_stats(path: Path, step: int = 2) -> Dict[str, Any]:
    w, h, rgb = load_png_rgb(path)
    total = 0
    non_black = 0
    sum_l = 0.0
    sum_l2 = 0.0
    for y in range(0, h, step):
        row_off = y * w * 3
        for x in range(0, w, step):
            idx = row_off + x * 3
            r, g, b = rgb[idx], rgb[idx + 1], rgb[idx + 2]
            luma = 0.299 * r + 0.587 * g + 0.114 * b
            sum_l += luma
            sum_l2 += luma * luma
            if r > 12 or g > 12 or b > 12:
                non_black += 1
            total += 1
    mean = sum_l / max(total, 1)
    var = max(0.0, (sum_l2 / max(total, 1)) - mean * mean)
    return {
        "width": w,
        "height": h,
        "mean_luma": round(mean, 2),
        "std_luma": round(math.sqrt(var), 2),
        "non_black_ratio": round(non_black / max(total, 1), 4),
    }


def image_diff_ratio(
    path_a: Path,
    path_b: Path,
    region: Optional[Tuple[int, int, int, int]] = None,
    threshold: int = 12,
    step: int = 2,
) -> float:
    wa, ha, ra = load_png_rgb(path_a)
    wb, hb, rb = load_png_rgb(path_b)
    if wa != wb or ha != hb:
        return 1.0
    x0, y0, x1, y1 = region if region is not None else (0, 0, wa, ha)
    x0 = max(0, min(wa, x0))
    x1 = max(0, min(wa, x1))
    y0 = max(0, min(ha, y0))
    y1 = max(0, min(ha, y1))
    total = 0
    diff = 0
    for y in range(y0, y1, step):
        row_off = y * wa * 3
        for x in range(x0, x1, step):
            idx = row_off + x * 3
            if (
                abs(ra[idx] - rb[idx]) > threshold
                or abs(ra[idx + 1] - rb[idx + 1]) > threshold
                or abs(ra[idx + 2] - rb[idx + 2]) > threshold
            ):
                diff += 1
            total += 1
    return diff / max(total, 1)


def _parse_driver_json(stdout: str) -> Optional[Dict[str, Any]]:
    """Parse JSON printed by win32_driver.exe even if Wine wraps output at 80 cols."""
    start = stdout.rfind("{")
    if start < 0:
        return None
    end = stdout.find("}", start)
    if end < 0:
        return None
    blob = stdout[start : end + 1].replace("\r", "").replace("\n", "")
    try:
        data = json.loads(blob)
        return data if isinstance(data, dict) else None
    except json.JSONDecodeError:
        return None


def _snapshot_files(folder: Path, pattern: str = "*") -> Set[str]:
    if not folder.is_dir():
        return set()
    return {p.name for p in folder.glob(pattern) if p.is_file()}


class GameSession:
    """Manages a live Flatpak/Proton instance of OpenCommand: Vanguard."""

    def __init__(
        self,
        width: int = 1280,
        height: int = 720,
        extra_args: Optional[List[str]] = None,
        screenshot_dir: Path = SCREENSHOT_DIR,
    ) -> None:
        self.width = width
        self.height = height
        self.extra_args = list(extra_args or [])
        self.screenshot_dir = Path(screenshot_dir)
        self.proc: Optional[subprocess.Popen[str]] = None
        self.window: Dict[str, Any] = {}
        self._baseline_crashes: Set[str] = set()
        self._baseline_replays: Set[str] = set()
        self._baseline_saves: Set[str] = set()
        self._backup_ini: Dict[Path, Optional[bytes]] = {}
        self._analyzed_crashes: Dict[str, Dict[str, Any]] = {}

    def _run_driver(self, args: List[str], timeout: int = 45) -> subprocess.CompletedProcess[str]:
        cmd = [
            "flatpak",
            "run",
            f"--filesystem={REPO_ROOT}",
            f"--cwd={REPO_ROOT}",
            APP_ID,
            "--proton-exec",
            str(DRIVER_EXE),
            *args,
        ]
        return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)

    def _backup_user_inis(self) -> None:
        for name in ("Options.ini", "Skirmish.ini"):
            p = DATA_DIR / name
            if p not in self._backup_ini:
                self._backup_ini[p] = p.read_bytes() if p.is_file() else None

    def restore_user_inis(self) -> None:
        for p, content in self._backup_ini.items():
            if content is None:
                if p.is_file():
                    p.unlink()
            else:
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_bytes(content)

    def start(self, wait_ms: int = 35000, settle_s: float = 4.0) -> Dict[str, Any]:
        ensure_driver_built()
        self.screenshot_dir.mkdir(parents=True, exist_ok=True)
        self._backup_user_inis()
        kill_game()

        self._baseline_crashes = _snapshot_files(CRASH_DIR, "CrashMZ-*.dmp")
        self._baseline_replays = _snapshot_files(REPLAY_DIR, "*")
        self._baseline_saves = _snapshot_files(SAVE_DIR, "*")

        launch_cmd = [
            "flatpak",
            "run",
            f"--filesystem={REPO_ROOT}",
            f"--cwd={REPO_ROOT}",
            APP_ID,
            "-win",
            "-xres",
            str(self.width),
            "-yres",
            str(self.height),
            "-nologo",
            *self.extra_args,
        ]
        self.proc = subprocess.Popen(
            launch_cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )

        # Let Proton launch opencommand.exe and spin up wineserver BEFORE
        # running win32_driver.exe so the helper attaches to the same wineserver.
        time.sleep(5.0)

        # Wait for the Win32 window via win32_driver inside Proton prefix
        res = self._run_driver(["wait", str(wait_ms)], timeout=max(45, wait_ms // 1000 + 20))
        if res.returncode != 0:
            raise RuntimeError(
                f"Game window did not appear within {wait_ms}ms.\n"
                f"stdout: {res.stdout}\nstderr: {res.stderr}"
            )
        parsed = _parse_driver_json(res.stdout)
        if not parsed:
            raise RuntimeError(f"Could not parse win32_driver JSON: {res.stdout!r}")
        self.window = parsed
        time.sleep(settle_s)
        # Re-check live window rect
        st = self.status()
        if st:
            self.window = st
        return self.window

    def status(self) -> Optional[Dict[str, Any]]:
        try:
            res = self._run_driver(["status"], timeout=15)
        except subprocess.TimeoutExpired:
            return None
        if res.returncode != 0:
            return None
        data = _parse_driver_json(res.stdout)
        if data is None:
            return None
        self.window = data
        return data

    def is_alive(self) -> bool:
        return self.status() is not None

    def error_dialog(self) -> str:
        st = self.status()
        if not st:
            return ""
        return str(st.get("error_dialog") or "")

    def client_size(self) -> Tuple[int, int]:
        cw = int(self.window.get("client_w") or self.width)
        ch = int(self.window.get("client_h") or self.height)
        return (cw, ch)

    def focus(self) -> None:
        self._run_driver(["focus"], timeout=15)

    def run_batch(self, cmds: List[str], timeout: int = 45) -> subprocess.CompletedProcess[str]:
        return self._run_driver(["batch", *cmds], timeout=timeout)

    def hover_xy(self, x: int, y: int, settle: float = 0.6) -> None:
        res = self._run_driver(["move", str(x), str(y)], timeout=15)
        if res.returncode != 0:
            raise RuntimeError(f"hover_xy({x},{y}) failed: {res.stderr}")
        if settle > 0:
            time.sleep(settle)

    def click_xy(self, x: int, y: int, settle: float = 0.8) -> None:
        res = self._run_driver(["click", str(x), str(y)], timeout=15)
        if res.returncode != 0:
            raise RuntimeError(f"click_xy({x},{y}) failed: {res.stderr}")
        if settle > 0:
            time.sleep(settle)

    def rclick_xy(self, x: int, y: int, settle: float = 0.5) -> None:
        res = self._run_driver(["rclick", str(x), str(y)], timeout=15)
        if res.returncode != 0:
            raise RuntimeError(f"rclick_xy({x},{y}) failed: {res.stderr}")
        if settle > 0:
            time.sleep(settle)

    def drag_xy(self, x1: int, y1: int, x2: int, y2: int, settle: float = 0.5) -> None:
        res = self._run_driver(["drag", str(x1), str(y1), str(x2), str(y2)], timeout=15)
        if res.returncode != 0:
            raise RuntimeError(f"drag_xy failed: {res.stderr}")
        if settle > 0:
            time.sleep(settle)

    def press_key(self, vk: int, settle: float = 0.5) -> None:
        res = self._run_driver(["key", f"0x{vk:X}"], timeout=15)
        if res.returncode != 0:
            raise RuntimeError(f"press_key(0x{vk:X}) failed: {res.stderr}")
        if settle > 0:
            time.sleep(settle)

    def hover_gadget(self, wnd_rel: str, gadget_name: str, settle: float = 0.6) -> Tuple[int, int]:
        cw, ch = self.client_size()
        x, y = wnd_coords.gadget_center(wnd_rel, gadget_name, cw, ch)
        self.hover_xy(x, y, settle=settle)
        return (x, y)

    def click_gadget(self, wnd_rel: str, gadget_name: str, settle: float = 0.9) -> Tuple[int, int]:
        cw, ch = self.client_size()
        x, y = wnd_coords.gadget_center(wnd_rel, gadget_name, cw, ch)
        self.click_xy(x, y, settle=settle)
        return (x, y)

    def screenshot(self, name: str, wait_after_s: float = 2.0) -> Path:
        st = self.status()
        if st is None:
            raise RuntimeError(f"Cannot take screenshot '{name}': game window is not alive")
        self.focus()
        time.sleep(0.35)
        self.screenshot_dir.mkdir(parents=True, exist_ok=True)
        out = self.screenshot_dir / (name if name.endswith(".png") else f"{name}.png")
        if out.exists():
            out.unlink()
        proc = subprocess.run(
            ["spectacle", "-b", "-n", "-a", "-o", str(out)],
            capture_output=True,
            text=True,
            timeout=20,
        )
        time.sleep(wait_after_s)
        if proc.returncode != 0:
            raise RuntimeError(f"spectacle failed (rc={proc.returncode}): {proc.stderr}")
        if not out.is_file() or out.stat().st_size == 0:
            raise RuntimeError(f"Screenshot file missing or empty: {out}")
        return out

    def new_crash_dumps(self, since: Optional[Set[str]] = None) -> List[Dict[str, Any]]:
        base = self._baseline_crashes if since is None else since
        cur = _snapshot_files(CRASH_DIR, "CrashMZ-*.dmp")
        new_names = sorted(cur - base)
        results: List[Dict[str, Any]] = []
        for name in new_names:
            if name not in self._analyzed_crashes:
                dmp_path = CRASH_DIR / name
                # Allow MiniDumper up to 2.0s to flush if the file is freshly created (0 bytes)
                for _ in range(4):
                    if dmp_path.is_file() and dmp_path.stat().st_size > 0:
                        break
                    time.sleep(0.5)
                if not dmp_path.is_file() or dmp_path.stat().st_size == 0:
                    info = {
                        "dump_path": str(dmp_path),
                        "error": "0-byte incomplete minidump (process crashed before flush)",
                    }
                else:
                    try:
                        info = minidump.analyze_minidump(dmp_path, symbolize=True)
                    except Exception as exc:
                        info = {"dump_path": str(dmp_path), "error": str(exc)}
                self._analyzed_crashes[name] = info
            results.append(self._analyzed_crashes[name])
        return results

    def snapshot_crashes(self) -> Set[str]:
        return _snapshot_files(CRASH_DIR, "CrashMZ-*.dmp")

    def read_user_ini(self, filename: str) -> Optional[str]:
        p = DATA_DIR / filename
        if not p.is_file():
            return None
        return p.read_text(encoding="utf-8", errors="ignore")

    def stop(self, restore_inis: bool = False) -> None:
        kill_game()
        if self.proc is not None:
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                try:
                    self.proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    pass
            for stream in (self.proc.stdout, self.proc.stderr):
                if stream is not None:
                    try:
                        stream.close()
                    except OSError:
                        pass
            self.proc = None
        if restore_inis:
            self.restore_user_inis()

    def __enter__(self) -> "GameSession":
        self.start()
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.stop(restore_inis=False)
