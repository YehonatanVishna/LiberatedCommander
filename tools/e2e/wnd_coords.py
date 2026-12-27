#!/usr/bin/env python3
"""WND geometry parser, coordinate scaler, and layout auditor for E2E tests."""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Optional, Tuple

REPO_ROOT = Path(__file__).resolve().parents[2]
WINDOW_DIR = REPO_ROOT / "build" / "liberatedcommander_assets" / "Window"

INTERACTIVE_TYPES = {
    "PUSHBUTTON",
    "CHECKBOX",
    "RADIOBUTTON",
    "ENTRYFIELD",
    "HORZSLIDER",
    "VERTSLIDER",
    "SCROLLLISTBOX",
    "COMBOBOX",
}


@dataclass
class WndGadget:
    wnd_file: str
    wtype: str = ""
    name: str = ""
    status: str = ""
    style: str = ""
    text: str = ""
    tooltip: str = ""
    sys_cb: str = "[None]"
    inp_cb: str = "[None]"
    draw_cb: str = "[None]"
    screen_rect: Optional[Tuple[int, int, int, int]] = None  # ul_x, ul_y, lr_x, lr_y
    creation_res: Tuple[int, int] = (800, 600)
    parent: Optional["WndGadget"] = None
    children: List["WndGadget"] = field(default_factory=list)

    @property
    def status_flags(self) -> set[str]:
        return {tok.strip() for tok in self.status.upper().split("+") if tok.strip()}

    @property
    def is_hidden(self) -> bool:
        return "HIDDEN" in self.status_flags

    @property
    def is_noinput(self) -> bool:
        return "NOINPUT" in self.status_flags

    @property
    def is_visible_in_initial_state(self) -> bool:
        cur: Optional[WndGadget] = self
        while cur is not None:
            if cur.is_hidden:
                return False
            cur = cur.parent
        return True


def _parse_rect(val: str) -> Optional[Tuple[int, int, int, int]]:
    m_ul = re.search(r"UPPERLEFT:\s*(-?\d+)\s+(-?\d+)", val, re.IGNORECASE)
    m_lr = re.search(r"BOTTOMRIGHT:\s*(-?\d+)\s+(-?\d+)", val, re.IGNORECASE)
    if not (m_ul and m_lr):
        return None
    return (int(m_ul.group(1)), int(m_ul.group(2)), int(m_lr.group(1)), int(m_lr.group(2)))


def _parse_res(val: str) -> Optional[Tuple[int, int]]:
    m = re.match(r"(-?\d+)\s+(-?\d+)", val.strip())
    if not m:
        return None
    return (int(m.group(1)), int(m.group(2)))


def parse_wnd_file(path: Path) -> List[WndGadget]:
    roots: List[WndGadget] = []
    stack: List[WndGadget] = []
    current: Optional[WndGadget] = None

    for raw in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        line = raw.strip()
        if not line:
            continue
        if line == "WINDOW":
            node = WndGadget(wnd_file=path.name)
            if stack:
                node.parent = stack[-1]
                stack[-1].children.append(node)
            else:
                roots.append(node)
            stack.append(node)
            current = node
            continue
        if line in ("CHILD", "ENDALLCHILDREN"):
            continue
        if line == "END":
            if stack:
                stack.pop()
            current = stack[-1] if stack else None
            continue
        if current is None or "=" not in line:
            continue
        key, val = line.split("=", 1)
        key = key.strip().upper()
        val = val.strip().rstrip(";").strip()
        if val.startswith('"') and val.endswith('"') and len(val) >= 2:
            val = val[1:-1]

        if key == "WINDOWTYPE":
            current.wtype = val.upper()
        elif key == "NAME":
            current.name = val
        elif key == "STATUS":
            current.status = val.upper()
        elif key == "STYLE":
            current.style = val.upper()
        elif key == "TEXT":
            current.text = val
        elif key == "TOOLTIPTEXT":
            current.tooltip = val
        elif key == "SYSTEMCALLBACK":
            current.sys_cb = val
        elif key == "INPUTCALLBACK":
            current.inp_cb = val
        elif key == "DRAWCALLBACK":
            current.draw_cb = val
        elif key == "SCREENRECT":
            # Parse UPPERLEFT/BOTTOMRIGHT and CREATIONRESOLUTION
            r = _parse_rect(val)
            if r is not None:
                current.screen_rect = r
            m_res = re.search(r"CREATIONRESOLUTION:\s*(\d+)\s+(\d+)", val, re.IGNORECASE)
            if m_res:
                current.creation_res = (int(m_res.group(1)), int(m_res.group(2)))
        elif key == "CREATIONRESOLUTION":
            res = _parse_res(val)
            if res is not None:
                current.creation_res = res

    return roots


def walk_gadgets(nodes: List[WndGadget]):
    for n in nodes:
        yield n
        yield from walk_gadgets(n.children)


def find_gadget(wnd_rel_path: str, gadget_name: str, window_dir: Path = WINDOW_DIR) -> WndGadget:
    path = window_dir / wnd_rel_path
    if not path.is_file():
        raise FileNotFoundError(f"WND file not found: {path}")
    roots = parse_wnd_file(path)
    target_full = gadget_name if ":" in gadget_name else f"{path.name}:{gadget_name}"
    for g in walk_gadgets(roots):
        if g.name == gadget_name or g.name == target_full:
            return g
    raise KeyError(f"Gadget '{gadget_name}' not found in {wnd_rel_path}")


def gadget_rect_scaled(
    wnd_rel_path: str,
    gadget_name: str,
    client_w: int,
    client_h: int,
    window_dir: Path = WINDOW_DIR,
) -> Tuple[int, int, int, int]:
    g = find_gadget(wnd_rel_path, gadget_name, window_dir=window_dir)
    if g.screen_rect is None:
        raise ValueError(f"Gadget '{gadget_name}' in {wnd_rel_path} has no SCREENRECT")
    cw, ch = g.creation_res
    sx = client_w / float(cw or 800)
    sy = client_h / float(ch or 600)
    x0, y0, x1, y1 = g.screen_rect
    return (int(round(x0 * sx)), int(round(y0 * sy)), int(round(x1 * sx)), int(round(y1 * sy)))


def gadget_center(
    wnd_rel_path: str,
    gadget_name: str,
    client_w: int,
    client_h: int,
    window_dir: Path = WINDOW_DIR,
) -> Tuple[int, int]:
    x0, y0, x1, y1 = gadget_rect_scaled(wnd_rel_path, gadget_name, client_w, client_h, window_dir=window_dir)
    return ((x0 + x1) // 2, (y0 + y1) // 2)


def _rects_overlap(a: Tuple[int, int, int, int], b: Tuple[int, int, int, int], min_px: int = 2) -> bool:
    ox = min(a[2], b[2]) - max(a[0], b[0])
    oy = min(a[3], b[3]) - max(a[1], b[1])
    return ox >= min_px and oy >= min_px


def audit_wnd_layout(path: Path) -> Dict[str, List[str]]:
    roots = parse_wnd_file(path)
    issues: Dict[str, List[str]] = {
        "zero_area": [],
        "out_of_bounds": [],
        "overlapping_siblings": [],
        "missing_text_or_label": [],
    }
    for g in walk_gadgets(roots):
        if g.screen_rect is None:
            continue
        x0, y0, x1, y1 = g.screen_rect
        cw, ch = g.creation_res
        if x1 <= x0 or y1 <= y0:
            issues["zero_area"].append(f"{path.name}:{g.name} rect={g.screen_rect}")
        if x0 < 0 or y0 < 0 or x1 > cw or y1 > ch:
            issues["out_of_bounds"].append(f"{path.name}:{g.name} rect={g.screen_rect} res={g.creation_res}")

        # Check overlapping visible interactive siblings within this container
        vis_interactive = [
            c for c in g.children
            if c.wtype in INTERACTIVE_TYPES
            and not c.is_hidden
            and not c.is_noinput
            and c.screen_rect is not None
        ]
        for i in range(len(vis_interactive)):
            for j in range(i + 1, len(vis_interactive)):
                a, b = vis_interactive[i], vis_interactive[j]
                assert a.screen_rect is not None and b.screen_rect is not None
                if _rects_overlap(a.screen_rect, b.screen_rect):
                    issues["overlapping_siblings"].append(
                        f"{path.name}: {a.name} {a.screen_rect} overlaps {b.name} {b.screen_rect}"
                    )

    return issues
