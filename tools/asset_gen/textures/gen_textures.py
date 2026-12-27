#!/usr/bin/env python3
"""Generate all textures, MappedImage atlases, splash BMP, app icon, and .ANI cursors
for LiberatedCommander.

Outputs under ``--out-dir``:
- ``Art/Textures/*.tga`` (512x512 BGRA UI atlases, screen textures, 3D model skins,
  ZHCA team-color skins, hardcoded engine textures, caustics, particle sprites)
- ``Art/Terrain/*.tga`` (6 seamless 256x256 24-bit terrain tiles)
- ``Data/INI/MappedImages/TextureSize_512/LiberatedCommanderUI.ini``
- ``Data/INI/MappedImages/HandCreated/LiberatedCommanderScreens.ini``
- ``data/cursors/*.ANI`` (all 48 Win32 RIFF ACON cursors matching roster.CURSOR_NAMES)
- ``Install_Final.bmp`` (640x480 24-bit splash bitmap with title overlay)

Optional:
- ``--update-icon`` overwrites ``GeneralsMD/Code/Main/Generals.ico`` (16/32/48/64/256).
"""

from __future__ import annotations

import argparse
import math
import random
import sys
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

from PIL import Image, ImageDraw, ImageEnhance, ImageFilter, ImageFont

REPO_ROOT = Path(__file__).resolve().parents[3]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen import roster
from tools.asset_gen.formats.ani_writer import write_ani
from tools.asset_gen.formats.tga_writer import (
    ImageRGBA,
    encode_zhca,
    format_mapped_images_ini,
    pack_atlas,
)

SRC_ART_DIR = REPO_ROOT / "assets_src" / "art"
DEFAULT_ICON_PATH = REPO_ROOT / "GeneralsMD" / "Code" / "Main" / "Generals.ico"

# Faction palette styling (primary, dark bg, light trim, accent)
FACTION_STYLE = {
    "America": ((56, 132, 224), (16, 28, 48), (165, 205, 250), (105, 195, 255)),
    "China": ((196, 52, 46), (42, 18, 18), (235, 175, 80), (240, 110, 60)),
    "GLA": ((210, 152, 48), (40, 30, 16), (238, 202, 128), (245, 195, 80)),
    "Shared": ((220, 168, 56), (20, 26, 36), (180, 195, 212), (245, 200, 90)),
}

# Verified 4x4 grid mapping for assets_src/art/cameos_insurgents.png
INSURGENT_SHEET_GRID: Dict[str, Tuple[int, int]] = {
    "Cam_INS_HQ": (0, 0),
    "Cam_INS_Sup": (0, 1),
    "Cam_INS_Bar": (0, 2),
    "Cam_INS_Fac": (0, 3),
    "Cam_INS_Drop": (1, 0),
    "Cam_INS_Tech": (1, 1),
    "Cam_INS_Tun": (1, 2),
    "Cam_INS_AA": (1, 3),
    "Cam_INS_SW": (2, 0),
    "Cam_INS_Work": (2, 1),
    "Cam_INS_TechV": (2, 2),
    "Cam_INS_Quad": (2, 3),
    "Cam_INS_HTank": (3, 0),
    "Cam_INS_Buggy": (3, 1),
    "Cam_INS_Scud": (3, 2),
    "Cam_INS_Inf": (3, 3),
}


# ---------------------------------------------------------------------------
# Helpers: PIL <-> ImageRGBA & Fonts
# ---------------------------------------------------------------------------

def pil_to_rgba(im: Image.Image) -> ImageRGBA:
    rgba = im.convert("RGBA")
    return ImageRGBA.from_bytes(rgba.width, rgba.height, rgba.tobytes())


def rgba_to_pil(img: ImageRGBA) -> Image.Image:
    return Image.frombytes("RGBA", (img.width, img.height), bytes(img.pixels))


def load_font(size: int, bold: bool = True) -> ImageFont.ImageFont:
    candidates = [
        "/usr/share/fonts/google-noto/NotoSans-ExtraBold.ttf" if bold else "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Bold.ttf" if bold else "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" if bold else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf" if bold else "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Bold.ttf" if bold else "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf" if bold else "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf" if bold else "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    ]
    for path in candidates:
        if Path(path).exists():
            try:
                return ImageFont.truetype(path, size=size)
            except OSError:
                pass
    return ImageFont.load_default()


def crop_fill(im: Image.Image, target_w: int, target_h: int) -> Image.Image:
    """Resize and center-crop ``im`` to exactly ``(target_w, target_h)``."""
    src_w, src_h = im.size
    target_ratio = target_w / target_h
    src_ratio = src_w / src_h
    if src_ratio > target_ratio:
        new_w = int(round(src_h * target_ratio))
        x0 = (src_w - new_w) // 2
        cropped = im.crop((x0, 0, x0 + new_w, src_h))
    else:
        new_h = int(round(src_w / target_ratio))
        y0 = (src_h - new_h) // 2
        cropped = im.crop((0, y0, src_w, y0 + new_h))
    return cropped.resize((target_w, target_h), Image.Resampling.LANCZOS)


def make_seamless(im: Image.Image, blend_frac: float = 0.22) -> Image.Image:
    """Offset-and-cosine-blend an RGB/RGBA image so edges wrap seamlessly."""
    rgb = im.convert("RGB")
    w, h = rgb.size
    # Create shifted copy (half width/height)
    shifted = Image.new("RGB", (w, h))
    hw, hh = w // 2, h // 2
    shifted.paste(rgb.crop((0, 0, hw, hh)), (w - hw, h - hh))
    shifted.paste(rgb.crop((hw, 0, w, hh)), (0, h - hh))
    shifted.paste(rgb.crop((0, hh, hw, h)), (w - hw, 0))
    shifted.paste(rgb.crop((hw, hh, w, h)), (0, 0))

    # Build smooth diamond/cosine mask that is 0 at borders and 1 in interior
    mask = Image.new("L", (w, h))
    mpx = mask.load()
    for y in range(h):
        dy = min(y, h - 1 - y) / max(1.0, (h * blend_frac))
        wy = 1.0 if dy >= 1.0 else 0.5 - 0.5 * math.cos(math.pi * dy)
        for x in range(w):
            dx = min(x, w - 1 - x) / max(1.0, (w * blend_frac))
            wx = 1.0 if dx >= 1.0 else 0.5 - 0.5 * math.cos(math.pi * dx)
            mpx[x, y] = int(round(255.0 * wx * wy))

    return Image.composite(rgb, shifted, mask)


def periodic_fbm(w: int, h: int, seed: int, octaves: Tuple[int, ...] = (4, 8, 16, 32, 64)) -> List[float]:
    """Generate seamless periodic fractal value noise in [0, 1] without numpy."""
    rng = random.Random(seed)
    acc = [0.0] * (w * h)
    total_amp = 0.0
    amp = 1.0
    for freq in octaves:
        grid = [[rng.random() for _ in range(freq)] for _ in range(freq)]
        fx_step = freq / w
        fy_step = freq / h
        for y in range(h):
            fy = y * fy_step
            y0 = int(fy) % freq
            y1 = (y0 + 1) % freq
            ty = fy - int(fy)
            sy = ty * ty * (3.0 - 2.0 * ty)
            row0 = grid[y0]
            row1 = grid[y1]
            off = y * w
            for x in range(w):
                fx = x * fx_step
                x0 = int(fx) % freq
                x1 = (x0 + 1) % freq
                tx = fx - int(fx)
                sx = tx * tx * (3.0 - 2.0 * tx)
                v0 = row0[x0] * (1.0 - sx) + row0[x1] * sx
                v1 = row1[x0] * (1.0 - sx) + row1[x1] * sx
                acc[off + x] += (v0 * (1.0 - sy) + v1 * sy) * amp
        total_amp += amp
        amp *= 0.52
    inv = 1.0 / max(1e-6, total_amp)
    return [v * inv for v in acc]


def lerp_color(c0: Tuple[int, int, int], c1: Tuple[int, int, int], t: float) -> Tuple[int, int, int]:
    t = max(0.0, min(1.0, t))
    return (
        int(round(c0[0] + (c1[0] - c0[0]) * t)),
        int(round(c0[1] + (c1[1] - c0[1]) * t)),
        int(round(c0[2] + (c1[2] - c0[2]) * t)),
    )


def build_gradient_rgb(w: int, h: int, top: Tuple[int, int, int], bot: Tuple[int, int, int]) -> Image.Image:
    im = Image.new("RGB", (w, h))
    dr = ImageDraw.Draw(im)
    for y in range(h):
        c = lerp_color(top, bot, y / max(1, h - 1))
        dr.line((0, y, w, y), fill=c)
    return im


def auto_pack_atlases(
    items: List[Tuple[str, ImageRGBA]],
    atlas_prefix: str,
    tex_dir: Path,
    size: int = 512,
    padding: int = 2,
) -> Tuple[List[Dict[str, object]], List[str]]:
    """Pack arbitrarily many sprites into 1+ 512x512 BGRA atlases automatically."""
    ordered = sorted(items, key=lambda kv: (-kv[1].height, kv[0]))
    pages: List[List[Tuple[str, ImageRGBA]]] = []
    cur_page: List[Tuple[str, ImageRGBA]] = []
    cx, cy, rh = padding, padding, 0

    for name, img in ordered:
        if img.width + 2 * padding > size or img.height + 2 * padding > size:
            raise ValueError(f"Sprite {name!r} ({img.width}x{img.height}) exceeds atlas {size}")
        if cx + img.width + padding > size:
            cx = padding
            cy += rh + padding
            rh = 0
        if cy + img.height + padding > size:
            pages.append(cur_page)
            cur_page = []
            cx, cy, rh = padding, padding, 0
        cur_page.append((name, img))
        cx += img.width + padding
        rh = max(rh, img.height)
    if cur_page:
        pages.append(cur_page)

    all_entries: List[Dict[str, object]] = []
    atlas_files: List[str] = []
    for idx, page_items in enumerate(pages, start=1):
        fname = f"{atlas_prefix}_{idx}.tga"
        atlas_img, entries = pack_atlas(page_items, size=size, padding=padding, texture_name=fname)
        atlas_img.save_tga(tex_dir / fname, bits=32, flip_v=True)
        all_entries.extend(entries)
        atlas_files.append(fname)
    return all_entries, atlas_files


# ---------------------------------------------------------------------------
# Procedural App Icon (Brushed Titanium & Amber-Gold Tactical Shield)
# ---------------------------------------------------------------------------

def generate_app_icon(size: int = 512) -> Image.Image:
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    dr = ImageDraw.Draw(im)
    cx = size / 2.0
    s = size / 512.0

    # Outer shield silhouette
    outer = [
        (cx, 24 * s),
        (456 * s, 96 * s),
        (444 * s, 276 * s),
        (372 * s, 408 * s),
        (cx, 488 * s),
        (140 * s, 408 * s),
        (68 * s, 276 * s),
        (56 * s, 96 * s),
    ]
    mid = [
        (cx, 48 * s),
        (430 * s, 114 * s),
        (418 * s, 268 * s),
        (354 * s, 388 * s),
        (cx, 460 * s),
        (158 * s, 388 * s),
        (94 * s, 268 * s),
        (82 * s, 114 * s),
    ]
    inner = [
        (cx, 74 * s),
        (402 * s, 132 * s),
        (392 * s, 260 * s),
        (334 * s, 366 * s),
        (cx, 430 * s),
        (178 * s, 366 * s),
        (120 * s, 260 * s),
        (110 * s, 132 * s),
    ]

    # Drop shadow
    shadow_poly = [(x, y + 10 * s) for x, y in outer]
    shadow_layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(shadow_layer).polygon(shadow_poly, fill=(0, 0, 0, 140))
    shadow_layer = shadow_layer.filter(ImageFilter.GaussianBlur(radius=10 * s))
    im.alpha_composite(shadow_layer)

    # Metallic titanium rim
    dr.polygon(outer, fill=(58, 68, 82, 255), outline=(22, 28, 36, 255))
    dr.polygon(mid, fill=(148, 162, 180, 255), outline=(218, 228, 240, 255))
    # Inner dark navy shield plate
    dr.polygon(inner, fill=(14, 24, 42, 255), outline=(226, 168, 52, 255))

    # Subtle diagonal brushed sheen across plate
    sheen = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    sdr = ImageDraw.Draw(sheen)
    for y in range(int(74 * s), int(430 * s), 2):
        alpha = int(max(0, 38 - abs(y - 190 * s) * 0.22))
        if alpha > 0:
            sdr.line((int(100 * s), y, int(412 * s), y - int(28 * s)), fill=(160, 195, 240, alpha), width=2)
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).polygon(inner, fill=255)
    im.paste(Image.alpha_composite(im, sheen), (0, 0), mask)

    # Corner tactical rivets
    for rx, ry in [(136, 148), (376, 148), (156, 270), (356, 270)]:
        r = 7 * s
        dr.ellipse((rx * s - r, ry * s - r, rx * s + r, ry * s + r), fill=(195, 205, 218, 255), outline=(35, 42, 54, 255))

    # Subtle crosshair ring behind chevrons
    dr.ellipse((cx - 108 * s, 146 * s, cx + 108 * s, 362 * s), outline=(66, 98, 142, 130), width=max(2, int(3 * s)))
    dr.line((cx, 128 * s, cx, 380 * s), fill=(66, 98, 142, 95), width=max(1, int(2 * s)))
    dr.line((cx - 122 * s, 254 * s, cx + 122 * s, 254 * s), fill=(66, 98, 142, 95), width=max(1, int(2 * s)))

    # Bold Amber-Gold Double Chevron (LiberatedCommander emblem)
    def draw_chevron(y_top: float, thickness: float, span: float) -> None:
        pts = [
            (cx, y_top * s),
            ((cx + span * s), (y_top + 96) * s),
            ((cx + span * s), (y_top + 96 + thickness) * s),
            (cx, (y_top + thickness) * s),
            ((cx - span * s), (y_top + 96 + thickness) * s),
            ((cx - span * s), (y_top + 96) * s),
        ]
        # Dark outline / shadow
        spts = [(x, y + 6 * s) for x, y in pts]
        dr.polygon(spts, fill=(10, 12, 16, 180))
        # Gold base
        dr.polygon(pts, fill=(224, 160, 42, 255), outline=(255, 232, 150, 255))
        # Bright top-bevel highlight facet (left wing brighter, right wing deeper)
        left_hi = [
            (cx, y_top * s),
            (cx, (y_top + thickness * 0.55) * s),
            ((cx - span * s), (y_top + 96 + thickness * 0.55) * s),
            ((cx - span * s), (y_top + 96) * s),
        ]
        right_hi = [
            (cx, y_top * s),
            ((cx + span * s), (y_top + 96) * s),
            ((cx + span * s), (y_top + 96 + thickness * 0.45) * s),
            (cx, (y_top + thickness * 0.45) * s),
        ]
        dr.polygon(left_hi, fill=(252, 214, 108, 255))
        dr.polygon(right_hi, fill=(196, 126, 26, 255))
        # Center apex gem star
        dr.polygon([
            (cx, (y_top - 4) * s),
            (cx + 10 * s, (y_top + thickness * 0.5) * s),
            (cx, (y_top + thickness + 2) * s),
            (cx - 10 * s, (y_top + thickness * 0.5) * s),
        ], fill=(255, 244, 198, 255))

    draw_chevron(156, 48, 128)
    draw_chevron(244, 48, 114)

    # Top metallic bevel gloss line
    dr.line([(86 * s, 116 * s), (cx, 52 * s), (426 * s, 116 * s)], fill=(235, 244, 255, 210), width=max(2, int(4 * s)))
    return im


# ---------------------------------------------------------------------------
# Splash Screen BMP (Install_Final.bmp)
# ---------------------------------------------------------------------------

def generate_splash_bmp(title_src: Image.Image, out_path: Path) -> None:
    im = crop_fill(title_src.convert("RGB"), 640, 480).convert("RGBA")
    overlay = Image.new("RGBA", (640, 480), (0, 0, 0, 0))
    odr = ImageDraw.Draw(overlay)

    # Subtle top vignette & strong bottom tactical banner
    for y in range(70):
        a = int(130 * (1.0 - y / 70.0))
        odr.line((0, y, 640, y), fill=(8, 12, 18, a))
    for y in range(340, 480):
        t = (y - 340) / 140.0
        a = int(218 * (t ** 0.75))
        odr.line((0, y, 640, y), fill=(10, 14, 22, a))

    # Crisp amber-gold accent rule
    odr.rectangle((28, 384, 612, 387), fill=(229, 169, 60, 255))
    odr.rectangle((28, 456, 612, 458), fill=(120, 142, 168, 160))

    im.alpha_composite(overlay)
    dr = ImageDraw.Draw(im)

    f_title = load_font(31, bold=True)
    f_sub = load_font(13, bold=True)
    f_tag = load_font(11, bold=False)

    title_text = "LIBERATEDCOMMANDER"
    sub_text = "OPEN-SOURCE REAL-TIME STRATEGY"
    dr.text((34, 398), title_text, font=f_title, fill=(0, 0, 0, 220))
    dr.text((32, 396), title_text, font=f_title, fill=(246, 204, 102, 255))
    dr.text((34, 434), sub_text, font=f_sub, fill=(208, 222, 240, 245))
    dr.text((572, 435), "v1.0.0", font=f_tag, fill=(180, 195, 212, 220))

    # Small corner icon stamp
    icon = generate_app_icon(64).resize((44, 44), Image.Resampling.LANCZOS)
    im.alpha_composite(icon, (570, 20))

    pil_to_rgba(im).save_bmp(out_path, width=640, height=480, bits=24)


# ---------------------------------------------------------------------------
# Terrain Tiles (6 seamless 256x256 24-bit TGAs)
# ---------------------------------------------------------------------------

def generate_procedural_terrain(kind: str, size: int = 256) -> Image.Image:
    n1 = periodic_fbm(size, size, seed={"sand": 101, "dirt": 202, "snow": 303, "asphalt": 404}[kind])
    n2 = periodic_fbm(size, size, seed={"sand": 111, "dirt": 212, "snow": 313, "asphalt": 414}[kind], octaves=(8, 16, 32, 64))
    rng = random.Random({"sand": 501, "dirt": 502, "snow": 503, "asphalt": 504}[kind])
    im = Image.new("RGB", (size, size))
    px = im.load()

    for y in range(size):
        vy = y / size
        off = y * size
        for x in range(size):
            vx = x / size
            a = n1[off + x]
            b = n2[off + x]
            grain = (rng.random() - 0.5) * 0.06
            if kind == "sand":
                ripple = 0.5 + 0.5 * math.sin((vx * 6.0 + vy * 2.0 + a * 1.4) * 2.0 * math.pi)
                t = max(0.0, min(1.0, 0.55 * a + 0.25 * ripple + 0.20 * b + grain))
                px[x, y] = lerp_color((168, 134, 86), (222, 192, 132), t)
            elif kind == "dirt":
                pebble = 1.0 if b > 0.78 else 0.0
                t = max(0.0, min(1.0, 0.65 * a + 0.35 * b + grain - 0.08 * pebble))
                c = lerp_color((88, 66, 46), (146, 114, 80), t)
                if pebble:
                    c = lerp_color(c, (158, 148, 132), 0.35)
                px[x, y] = c
            elif kind == "snow":
                drift = 0.5 + 0.5 * math.sin((vy * 4.0 + vx * 1.0 + a * 1.2) * 2.0 * math.pi)
                t = max(0.0, min(1.0, 0.5 * a + 0.3 * drift + 0.2 * b + grain * 0.5))
                px[x, y] = lerp_color((194, 212, 232), (242, 246, 250), t)
            else:  # asphalt
                crack = abs(a - 0.5)
                t = max(0.0, min(1.0, 0.5 * a + 0.5 * b + grain * 1.6))
                c = lerp_color((42, 46, 52), (82, 88, 96), t)
                if crack < 0.012:
                    c = lerp_color(c, (26, 28, 32), 0.7)
                px[x, y] = c

    # Subtle tar seams on asphalt for urban character
    if kind == "asphalt":
        dr = ImageDraw.Draw(im)
        for p in (0, size // 2):
            dr.line((0, p, size, p), fill=(30, 32, 36), width=2)
            dr.line((p, 0, p, size), fill=(32, 35, 40), width=1)
    return im


def generate_terrains(terrain_dir: Path) -> Dict[str, Image.Image]:
    terrain_dir.mkdir(parents=True, exist_ok=True)
    results: Dict[str, Image.Image] = {}

    # AI-generated terrain textures (seam-blended and resized to 256x256)
    rock_src = Image.open(SRC_ART_DIR / "terrain_desert_rock.png").resize((256, 256), Image.Resampling.LANCZOS)
    rock_tile = make_seamless(rock_src, 0.22)
    pil_to_rgba(rock_tile).save_tga(terrain_dir / "terrain_desert_rock.tga", bits=24, flip_v=True)
    results["rock"] = rock_tile

    grass_src = Image.open(SRC_ART_DIR / "terrain_grass.png").resize((256, 256), Image.Resampling.LANCZOS)
    grass_tile = make_seamless(grass_src, 0.24)
    pil_to_rgba(grass_tile).save_tga(terrain_dir / "terrain_grass.tga", bits=24, flip_v=True)
    results["grass"] = grass_tile

    # 4 seamless procedural terrains
    for kind, fname in [
        ("sand", "terrain_desert_sand.tga"),
        ("dirt", "terrain_dirt.tga"),
        ("snow", "terrain_snow.tga"),
        ("asphalt", "terrain_urban_asphalt.tga"),
    ]:
        tile = generate_procedural_terrain(kind, 256)
        pil_to_rgba(tile).save_tga(terrain_dir / fname, bits=24, flip_v=True)
        results[kind] = tile

    return results


# ---------------------------------------------------------------------------
# Crisp 64x64 Tactical Cameo Cards (drawn at 128x128 -> LANCZOS downsampled)
# ---------------------------------------------------------------------------

def _cameo_frame(side: str, sz: int = 128) -> Image.Image:
    prim, bg, trim, acc = FACTION_STYLE.get(side, FACTION_STYLE["Shared"])
    im = Image.new("RGBA", (sz, sz), bg + (255,))
    dr = ImageDraw.Draw(im)

    # Subtle vertical gradient interior
    for y in range(6, sz - 6):
        t = (y - 6) / max(1, sz - 12)
        c = lerp_color((min(255, bg[0] + 22), min(255, bg[1] + 26), min(255, bg[2] + 34)), bg, t)
        dr.line((6, y, sz - 7, y), fill=c + (255,))

    # Subtle radial backlight glow
    glow = Image.new("RGBA", (sz, sz), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((18, 16, sz - 18, sz - 16), fill=prim + (75,))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=14))
    im.alpha_composite(glow)

    # Diagonal tactical grid lines
    for i in range(-sz, sz * 2, 18):
        dr.line((i, 6, i - sz, sz - 6), fill=(255, 255, 255, 10), width=1)

    # Metallic bevel border
    dr.rectangle((0, 0, sz - 1, sz - 1), outline=(10, 12, 16, 255), width=2)
    dr.rectangle((2, 2, sz - 3, sz - 3), outline=prim + (255,), width=3)
    dr.line((4, 4, sz - 5, 4), fill=trim + (220,), width=2)
    dr.line((4, 4, 4, sz - 5), fill=trim + (200,), width=2)
    dr.line((4, sz - 5, sz - 5, sz - 5), fill=(12, 14, 18, 220), width=2)
    dr.line((sz - 5, 4, sz - 5, sz - 5), fill=(12, 14, 18, 220), width=2)
    # Corner accent ticks
    for cx, cy in ((6, 6), (sz - 12, 6), (6, sz - 12), (sz - 12, sz - 12)):
        dr.rectangle((cx, cy, cx + 6, cy + 6), fill=acc + (210,))
    return im


def _draw_glyph(dr: ImageDraw.ImageDraw, shape: str, side: str, sz: int = 128) -> None:
    prim, bg, trim, acc = FACTION_STYLE.get(side, FACTION_STYLE["Shared"])
    body = lerp_color(prim, (230, 236, 245), 0.35)
    dark = lerp_color(prim, (18, 22, 28), 0.55)
    hi = trim
    cx, cy = sz // 2, sz // 2

    def sh_poly(pts, fill=body, outline=hi, w=2):
        dr.polygon([(x + 3, y + 4) for x, y in pts], fill=(0, 0, 0, 120))
        dr.polygon(pts, fill=fill, outline=outline)
        if w > 1:
            dr.line(pts + [pts[0]], fill=outline, width=w)

    def sh_rect(box, fill=body, outline=hi, w=2):
        x0, y0, x1, y1 = box
        dr.rectangle((x0 + 3, y0 + 4, x1 + 3, y1 + 4), fill=(0, 0, 0, 110))
        dr.rectangle(box, fill=fill, outline=outline, width=w)

    # ---- Buildings ----
    if shape.startswith("hq"):
        sh_poly([(24, 92), (104, 92), (96, 56), (32, 56)], fill=dark)
        sh_rect((40, 38, 88, 66), fill=body)
        sh_rect((52, 28, 76, 42), fill=hi)
        dr.line((64, 14, 64, 28), fill=acc, width=4)
        dr.ellipse((58, 12, 70, 24), fill=acc)
        dr.rectangle((46, 72, 82, 92), fill=(24, 30, 38))
        dr.ellipse((28, 42, 42, 56), fill=hi)
    elif shape.startswith("power"):
        sh_poly([(32, 98), (44, 42), (62, 42), (72, 98)], fill=body)
        sh_poly([(64, 98), (72, 52), (88, 52), (96, 98)], fill=dark)
        # Lightning bolt
        sh_poly([(70, 22), (52, 56), (66, 56), (54, 88), (82, 48), (66, 48)], fill=(255, 220, 72), outline=(255, 250, 200))
    elif shape.startswith("supply"):
        sh_rect((20, 62, 108, 94), fill=dark)
        sh_rect((28, 44, 58, 70), fill=(212, 168, 72))
        sh_rect((62, 48, 94, 72), fill=(182, 138, 56))
        sh_poly([(24, 44), (64, 28), (104, 44)], fill=body)
    elif shape.startswith("barracks"):
        sh_poly([(20, 88), (20, 52), (64, 32), (108, 52), (108, 88)], fill=body)
        sh_rect((52, 62, 76, 88), fill=(22, 26, 34))
        dr.polygon([(64, 36), (72, 50), (56, 50)], fill=acc)
        dr.rectangle((28, 60, 44, 74), fill=(180, 220, 255))
        dr.rectangle((84, 60, 100, 74), fill=(180, 220, 255))
    elif shape.startswith("factory"):
        sh_rect((20, 50, 108, 92), fill=dark)
        sh_poly([(20, 50), (42, 34), (42, 50), (64, 34), (64, 50), (86, 34), (86, 50), (108, 34), (108, 50)], fill=body)
        sh_rect((32, 64, 76, 92), fill=(20, 24, 30))
        dr.rectangle((84, 60, 98, 78), fill=acc)
    elif shape.startswith("airfield"):
        sh_poly([(14, 86), (114, 86), (96, 58), (32, 58)], fill=dark)
        dr.line((26, 72, 102, 72), fill=(245, 212, 92), width=4)
        sh_poly([(64, 22), (82, 46), (68, 46), (68, 58), (60, 58), (60, 46), (46, 46)], fill=hi)
    elif shape.startswith("tech") or shape.startswith("sig"):
        sh_rect((30, 62, 98, 94), fill=dark)
        sh_rect((42, 38, 86, 66), fill=body)
        dr.arc((36, 12, 92, 58), 195, 345, fill=acc, width=5)
        dr.arc((46, 20, 82, 52), 195, 345, fill=hi, width=3)
        dr.line((64, 38, 64, 18), fill=acc, width=4)
        dr.ellipse((59, 13, 69, 23), fill=(255, 235, 160))
    elif shape.startswith("turret"):
        sh_poly([(30, 92), (98, 92), (88, 68), (40, 68)], fill=dark)
        dr.ellipse((42, 44, 86, 80), fill=body, outline=hi, width=2)
        dr.line((66, 56, 106, 28), fill=acc, width=8)
        dr.line((66, 56, 106, 28), fill=hi, width=3)
    elif shape.startswith("bunker"):
        sh_poly([(18, 90), (26, 54), (102, 54), (110, 90)], fill=body)
        sh_rect((30, 62, 98, 70), fill=(18, 22, 28))
        sh_poly([(36, 54), (48, 42), (80, 42), (92, 54)], fill=dark)
        dr.line((64, 48, 102, 38), fill=acc, width=5)
    elif shape.startswith("drop"):
        sh_poly([(24, 84), (104, 84), (92, 64), (36, 64)], fill=dark)
        sh_rect((48, 36, 80, 62), fill=(225, 180, 72))
        dr.arc((36, 12, 92, 46), 180, 360, fill=hi, width=5)
        dr.line((40, 28, 52, 44), fill=hi, width=2)
        dr.line((88, 28, 76, 44), fill=hi, width=2)
    elif shape.startswith("sw"):
        sh_poly([(22, 94), (106, 94), (94, 70), (34, 70)], fill=dark)
        # Radiation / orbital strike flare
        dr.polygon([(64, 10), (74, 44), (106, 36), (78, 58), (64, 92), (50, 58), (22, 36), (54, 44)], fill=(255, 178, 54), outline=(255, 245, 190))
        dr.ellipse((50, 38, 78, 66), fill=(255, 246, 200))
    elif shape.startswith("trap"):
        dr.ellipse((28, 40, 100, 96), fill=(48, 42, 34), outline=hi, width=2)
        dr.ellipse((46, 54, 82, 82), fill=(205, 58, 42), outline=(255, 200, 90), width=3)
        dr.ellipse((58, 63, 70, 73), fill=(255, 230, 100))

    # ---- Units ----
    elif shape.startswith("dozer"):
        sh_rect((28, 54, 84, 82), fill=body)
        sh_rect((34, 38, 64, 58), fill=(228, 178, 56))
        sh_poly([(84, 46), (102, 48), (106, 86), (86, 88)], fill=(220, 175, 65))
        dr.rectangle((22, 78, 86, 92), fill=(36, 40, 46), outline=hi, width=2)
    elif shape.startswith("vtol"):
        sh_rect((38, 48, 90, 74), fill=body)
        sh_rect((22, 42, 46, 52), fill=hi)
        sh_rect((82, 42, 106, 52), fill=hi)
        dr.ellipse((14, 32, 48, 46), outline=acc, width=4)
        dr.ellipse((80, 32, 114, 46), outline=acc, width=4)
        sh_poly([(46, 74), (82, 74), (76, 88), (52, 88)], fill=dark)
    elif shape.startswith("veh_truck"):
        sh_rect((22, 52, 74, 80), fill=body)
        sh_rect((74, 46, 102, 80), fill=hi)
        dr.ellipse((28, 72, 48, 92), fill=(28, 32, 38), outline=hi, width=2)
        dr.ellipse((78, 72, 98, 92), fill=(28, 32, 38), outline=hi, width=2)
    elif shape.startswith("inf"):
        # Tactical soldier silhouette
        dr.ellipse((50, 20, 78, 48), fill=body, outline=hi, width=2)
        sh_poly([(44, 50), (84, 50), (80, 82), (48, 82)], fill=body)
        dr.line((56, 82, 50, 104), fill=hi, width=7)
        dr.line((72, 82, 78, 104), fill=hi, width=7)
        if "hero" in shape:
            dr.line((32, 60, 108, 42), fill=(255, 224, 96), width=5)
            dr.polygon([(64, 10), (69, 20), (80, 20), (71, 26), (74, 36), (64, 30), (54, 36), (57, 26), (48, 20), (59, 20)], fill=(255, 212, 68))
        elif "at" in shape:
            dr.line((34, 56, 102, 36), fill=acc, width=8)
            dr.polygon([(104, 35), (90, 32), (94, 44)], fill=(255, 190, 70))
        elif "sab" in shape:
            dr.ellipse((76, 56, 98, 78), fill=(235, 72, 50), outline=(255, 220, 110), width=2)
        else:
            dr.line((48, 60, 100, 52), fill=hi, width=5)
    elif "ovl" in shape or "htank" in shape:
        sh_rect((16, 62, 112, 92), fill=(36, 40, 48))
        sh_poly([(24, 62), (34, 46), (94, 46), (104, 62)], fill=body)
        sh_rect((42, 32, 84, 52), fill=hi)
        dr.line((76, 37, 112, 32), fill=acc, width=5)
        if "ovl" in shape:
            dr.line((76, 45, 112, 40), fill=acc, width=5)
    elif "tank" in shape or "flame" in shape:
        sh_rect((18, 66, 110, 92), fill=(34, 38, 44))
        sh_poly([(24, 66), (34, 50), (96, 50), (104, 66)], fill=body)
        sh_rect((44, 36, 82, 54), fill=hi)
        dr.line((74, 42, 112, 36), fill=acc, width=6)
        if "flame" in shape:
            dr.polygon([(106, 26), (120, 36), (106, 46), (112, 36)], fill=(255, 145, 38))
    elif "arty" in shape or "mlrs" in shape or "scud" in shape:
        sh_rect((18, 68, 108, 92), fill=dark)
        sh_poly([(28, 68), (82, 32), (96, 48), (44, 72)], fill=acc)
        sh_rect((78, 52, 104, 72), fill=body)
        dr.ellipse((24, 80, 44, 98), fill=(26, 30, 36), outline=hi, width=2)
        dr.ellipse((80, 80, 100, 98), fill=(26, 30, 36), outline=hi, width=2)
    elif "gat" in shape or "quad" in shape:
        sh_rect((20, 62, 108, 90), fill=dark)
        sh_rect((46, 42, 82, 66), fill=body)
        dr.line((68, 46, 106, 24), fill=acc, width=4)
        dr.line((74, 54, 110, 32), fill=hi, width=4)
    elif "ecm" in shape or "jam" in shape:
        sh_rect((20, 56, 106, 84), fill=body)
        dr.rectangle((78, 48, 102, 62), fill=hi)
        dr.ellipse((28, 76, 48, 96), fill=(26, 30, 36), outline=hi, width=2)
        dr.ellipse((80, 76, 100, 96), fill=(26, 30, 36), outline=hi, width=2)
        dr.arc((32, 16, 88, 58), 200, 340, fill=(100, 225, 255), width=4)
        dr.arc((42, 24, 78, 50), 200, 340, fill=(210, 245, 255), width=3)
        dr.ellipse((54, 38, 66, 50), fill=(100, 225, 255))
    elif "med" in shape:
        sh_rect((20, 46, 106, 86), fill=(228, 236, 246))
        dr.rectangle((56, 52, 72, 80), fill=(212, 46, 46))
        dr.rectangle((48, 58, 80, 74), fill=(212, 46, 46))
        dr.ellipse((28, 76, 46, 94), fill=(30, 34, 40), outline=hi, width=2)
        dr.ellipse((82, 76, 100, 94), fill=(30, 34, 40), outline=hi, width=2)
    elif "crawl" in shape or "chem" in shape:
        sh_rect((18, 56, 106, 84), fill=body)
        dr.rectangle((78, 48, 102, 62), fill=hi)
        dr.ellipse((26, 76, 46, 96), fill=(26, 30, 36), outline=hi, width=2)
        dr.ellipse((80, 76, 100, 96), fill=(26, 30, 36), outline=hi, width=2)
        if "chem" in shape:
            dr.ellipse((28, 30, 76, 62), fill=(98, 206, 78), outline=(200, 255, 160), width=3)
            dr.line((52, 30, 52, 62), fill=(34, 96, 26), width=3)
        else:
            sh_rect((26, 38, 76, 58), fill=hi)
            dr.ellipse((54, 76, 74, 96), fill=(26, 30, 36), outline=hi, width=2)
    elif "buggy" in shape or "humv" in shape:
        sh_poly([(18, 78), (34, 52), (82, 52), (108, 70), (104, 82)], fill=body)
        dr.ellipse((26, 70, 50, 94), fill=(28, 32, 36), outline=hi, width=3)
        dr.ellipse((78, 70, 102, 94), fill=(28, 32, 36), outline=hi, width=3)
        dr.line((62, 52, 88, 34), fill=acc, width=5)
    elif "air_stealth" in shape:
        sh_poly([(64, 22), (114, 80), (88, 86), (64, 70), (40, 86), (14, 80)], fill=(68, 76, 88), outline=hi)
        dr.polygon([(64, 34), (72, 54), (56, 54)], fill=acc)
    elif "air_jet" in shape:
        sh_poly([(64, 16), (76, 52), (112, 76), (76, 76), (72, 102), (64, 94), (56, 102), (52, 76), (16, 76), (52, 52)], fill=body)
        dr.polygon([(64, 26), (70, 44), (58, 44)], fill=(120, 215, 255))
    elif "air_heli" in shape:
        dr.line((16, 36, 112, 36), fill=acc, width=5)
        dr.line((64, 36, 64, 54), fill=hi, width=5)
        sh_poly([(24, 62), (78, 52), (102, 68), (82, 80), (40, 74)], fill=body)
        dr.line((40, 86, 88, 86), fill=hi, width=4)

    # ---- Shared Icons ----
    elif shape == "flag":
        dr.line((34, 20, 34, 106), fill=hi, width=6)
        sh_poly([(36, 24), (100, 36), (36, 58)], fill=acc)
    elif shape == "crate":
        sh_rect((28, 34, 100, 96), fill=(198, 152, 68))
        dr.line((28, 65, 100, 65), fill=dark, width=4)
        dr.line((64, 34, 64, 96), fill=dark, width=4)
        dr.line((32, 38, 96, 92), fill=hi, width=3)
    elif shape == "shield":
        sh_poly([(64, 18), (100, 34), (92, 78), (64, 104), (36, 78), (28, 34)], fill=body)
        dr.polygon([(64, 30), (86, 42), (80, 72), (64, 90), (48, 72), (42, 42)], fill=acc)
    elif shape == "emp":
        dr.ellipse((24, 24, 104, 104), outline=(100, 228, 255), width=5)
        sh_poly([(70, 20), (46, 66), (66, 66), (54, 106), (86, 56), (66, 56)], fill=(120, 238, 255), outline=(255, 255, 255))
    elif shape == "star":
        pts = []
        for i in range(10):
            ang = math.radians(-90 + i * 36)
            r = 44 if i % 2 == 0 else 19
            pts.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
        sh_poly(pts, fill=(248, 200, 64), outline=(255, 242, 180))
    elif shape == "ammo":
        for ox in (-20, 0, 20):
            sh_rect((cx + ox - 7, 46, cx + ox + 7, 94), fill=(214, 168, 56))
            sh_poly([(cx + ox - 7, 46), (cx + ox, 22), (cx + ox + 7, 46)], fill=(238, 98, 54))
    elif shape == "wrench":
        dr.line((32, 96, 92, 36), fill=hi, width=14)
        dr.ellipse((74, 18, 108, 52), fill=hi)
        dr.polygon([(88, 28), (112, 16), (108, 42)], fill=bg)
        dr.ellipse((22, 82, 46, 106), fill=acc)
    elif shape == "air":
        sh_poly([(64, 18), (78, 54), (112, 74), (76, 74), (72, 100), (64, 92), (56, 100), (52, 74), (16, 74), (50, 54)], fill=acc)
    elif shape == "para":
        dr.pieslice((24, 18, 104, 86), 180, 360, fill=hi, outline=acc, width=3)
        dr.line((28, 52, 64, 90), fill=hi, width=2)
        dr.line((100, 52, 64, 90), fill=hi, width=2)
        dr.line((64, 52, 64, 90), fill=hi, width=2)
        dr.ellipse((56, 86, 72, 102), fill=acc)
    elif shape == "radar":
        dr.ellipse((22, 22, 106, 106), fill=(12, 36, 26), outline=(88, 225, 132), width=4)
        dr.ellipse((40, 40, 88, 88), outline=(72, 195, 110), width=2)
        dr.line((64, 64, 96, 36), fill=(140, 255, 175), width=4)
        dr.ellipse((78, 40, 88, 50), fill=(255, 220, 90))
    elif shape == "mine":
        dr.ellipse((34, 34, 94, 94), fill=(72, 78, 88), outline=hi, width=3)
        for ang_deg in range(0, 360, 45):
            a = math.radians(ang_deg)
            dr.line((cx + 28 * math.cos(a), cy + 28 * math.sin(a), cx + 44 * math.cos(a), cy + 44 * math.sin(a)), fill=acc, width=6)
        dr.ellipse((54, 54, 74, 74), fill=(232, 62, 48))
    elif shape == "ambush":
        for ox, oy in ((38, 60), (64, 48), (90, 60)):
            dr.ellipse((ox - 10, oy - 16, ox + 10, oy + 4), fill=acc)
            sh_poly([(ox - 12, oy + 4), (ox + 12, oy + 4), (ox + 14, oy + 32), (ox - 14, oy + 32)], fill=body)
    elif shape == "sell":
        f = load_font(78, bold=True)
        dr.text((66, 66), "$", font=f, fill=(0, 0, 0, 160), anchor="mm")
        dr.text((64, 64), "$", font=f, fill=(92, 232, 116, 255), anchor="mm")
    elif shape == "stop":
        sh_rect((34, 34, 94, 94), fill=(216, 56, 56), outline=(255, 190, 180))
    elif shape == "attack_move":
        dr.ellipse((28, 28, 100, 100), outline=(240, 74, 60), width=5)
        dr.line((64, 16, 64, 112), fill=(255, 140, 100), width=3)
        dr.line((16, 64, 112, 64), fill=(255, 140, 100), width=3)
    elif shape == "guard":
        sh_poly([(64, 20), (96, 36), (90, 78), (64, 102), (38, 78), (32, 36)], fill=(70, 155, 235))
    elif shape == "beacon":
        dr.line((64, 20, 64, 98), fill=acc, width=6)
        dr.ellipse((40, 78, 88, 102), outline=acc, width=4)
        dr.polygon([(64, 16), (78, 34), (50, 34)], fill=(255, 235, 120))
    elif shape == "cancel":
        dr.line((30, 30, 98, 98), fill=(235, 62, 54), width=12)
        dr.line((98, 30, 30, 98), fill=(235, 62, 54), width=12)
    else:
        dr.ellipse((32, 32, 96, 96), fill=body, outline=acc, width=4)


def make_cameo(shape: str, side: str) -> ImageRGBA:
    im = _cameo_frame(side, 128)
    _draw_glyph(ImageDraw.Draw(im), shape, side, 128)
    return pil_to_rgba(im.resize((64, 64), Image.Resampling.LANCZOS))


def slice_insurgent_cameos() -> Dict[str, ImageRGBA]:
    sheet = Image.open(SRC_ART_DIR / "cameos_insurgents.png").convert("RGBA")
    cw = sheet.width // 4
    ch = sheet.height // 4
    inset = 6
    out: Dict[str, ImageRGBA] = {}
    for name, (row, col) in INSURGENT_SHEET_GRID.items():
        x0 = col * cw + inset
        y0 = row * ch + inset
        x1 = (col + 1) * cw - inset
        y1 = (row + 1) * ch - inset
        cell = sheet.crop((x0, y0, x1, y1)).resize((64, 64), Image.Resampling.LANCZOS)
        dr = ImageDraw.Draw(cell)
        dr.rectangle((0, 0, 63, 63), outline=(18, 14, 10, 255), width=1)
        dr.rectangle((1, 1, 62, 62), outline=(218, 162, 62, 235), width=1)
        dr.line((1, 1, 62, 1), fill=(248, 214, 134, 215), width=1)
        out[name] = pil_to_rgba(cell)
    return out


# ---------------------------------------------------------------------------
# Hardcoded UI Chrome, Bars, Borders, Stars, Lobby Icons
# ---------------------------------------------------------------------------

def _bevel_rect(w: int, h: int, fill, light, dark, border=1) -> ImageRGBA:
    im = Image.new("RGBA", (w, h), fill)
    dr = ImageDraw.Draw(im)
    if border > 0:
        dr.line((0, 0, w - 1, 0), fill=light, width=border)
        dr.line((0, 0, 0, h - 1), fill=light, width=border)
        dr.line((0, h - 1, w - 1, h - 1), fill=dark, width=border)
        dr.line((w - 1, 0, w - 1, h - 1), fill=dark, width=border)
    return pil_to_rgba(im)


def _draw_star_icon(w: int, h: int, fill, outline) -> ImageRGBA:
    im = Image.new("RGBA", (w * 2, h * 2), (0, 0, 0, 0))
    dr = ImageDraw.Draw(im)
    cx, cy = w, h
    r_out = min(w, h) * 0.88
    r_in = r_out * 0.42
    pts = []
    for i in range(10):
        ang = math.radians(-90 + i * 36)
        r = r_out if i % 2 == 0 else r_in
        pts.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    dr.polygon(pts, fill=fill, outline=outline)
    return pil_to_rgba(im.resize((w, h), Image.Resampling.LANCZOS))


def build_ui_sprites() -> List[Tuple[str, ImageRGBA]]:
    sprites: List[Tuple[str, ImageRGBA]] = []
    add = lambda name, img: sprites.append((name, img))

    slate = (20, 27, 38, 255)
    slate_hi = (72, 92, 118, 255)
    slate_lo = (8, 12, 18, 255)
    amber = (229, 169, 60, 255)
    amber_hi = (255, 224, 132, 255)

    # Loading bar
    for name, c0, c1 in [
        ("LoadingBar_Progress", (200, 138, 34, 255), (250, 206, 86, 255)),
        ("LoadingBar_ProgressCenter1", (184, 124, 28, 255), (240, 192, 72, 255)),
        ("LoadingBar_ProgressCenter2", (212, 154, 42, 255), (255, 218, 106, 255)),
        ("LoadingBar_ProgressCenter3", (232, 174, 56, 255), (255, 232, 136, 255)),
    ]:
        im = Image.new("RGBA", (32, 16))
        dr = ImageDraw.Draw(im)
        for y in range(16):
            c = lerp_color(c1[:3], c0[:3], y / 15.0)
            dr.line((0, y, 31, y), fill=c + (255,))
        add(name, pil_to_rgba(im))

    # General Star buttons
    add("BarButtonGenStarON", _draw_star_icon(32, 32, (250, 204, 68, 255), (255, 244, 195, 255)))
    add("BarButtonGenStarOFF", _draw_star_icon(32, 32, (74, 82, 96, 255), (120, 132, 148, 255)))

    # Score screen / rank chevrons
    for idx, col in [(1, (186, 136, 78, 255)), (2, (196, 206, 220, 255)), (3, (248, 202, 72, 255))]:
        im = Image.new("RGBA", (32, 24), (0, 0, 0, 0))
        dr = ImageDraw.Draw(im)
        for k in range(idx):
            y0 = 2 + k * 6
            dr.polygon([(4, y0 + 6), (16, y0), (28, y0 + 6), (28, y0 + 9), (16, y0 + 3), (4, y0 + 9)], fill=col)
        add(f"SSChevron{idx}L", pil_to_rgba(im))

    # Power bar points & segments
    for suffix, col, hi in [
        ("G", (62, 212, 92, 255), (168, 255, 184, 255)),
        ("Y", (240, 200, 56, 255), (255, 242, 168, 255)),
        ("R", (226, 62, 54, 255), (255, 168, 160, 255)),
    ]:
        add(f"PowerPoint{suffix}", _bevel_rect(12, 12, col, hi, (18, 20, 24, 255)))
    add("PowerBarSlider", _bevel_rect(14, 6, (235, 240, 248, 255), (255, 255, 255, 255), (40, 46, 56, 255)))

    for label, col, hi in [
        ("Green", (54, 198, 86, 255), (146, 246, 168, 255)),
        ("Yellow", (236, 192, 52, 255), (255, 238, 150, 255)),
        ("Red", (218, 56, 48, 255), (255, 150, 140, 255)),
    ]:
        add(f"PowerBar{label}", _bevel_rect(24, 10, col, hi, (18, 20, 24, 255)))
        add(f"PowerBar{label}EndL", _bevel_rect(10, 10, col, hi, (18, 20, 24, 255)))
        add(f"PowerBar{label}EndR", _bevel_rect(10, 10, col, hi, (18, 20, 24, 255)))

    # Gen Exp bars
    add("GenExpBarTop1", _bevel_rect(32, 8, amber, amber_hi, (96, 62, 14, 255)))
    add("GenExpBarBottom1", _bevel_rect(32, 8, (148, 98, 22, 255), amber, (40, 26, 8, 255)))
    add("GenExpBar1", _bevel_rect(32, 12, amber, amber_hi, (88, 56, 12, 255)))

    # Tech Building & Cash icons
    tb = Image.new("RGBA", (32, 32), (0, 0, 0, 0))
    tdr = ImageDraw.Draw(tb)
    tdr.rectangle((4, 10, 28, 28), fill=(120, 145, 178, 255), outline=(225, 236, 248, 255), width=2)
    tdr.polygon([(16, 2), (26, 10), (6, 10)], fill=amber)
    tdr.rectangle((12, 18, 20, 28), fill=(22, 28, 38, 255))
    add("TecBuilding", pil_to_rgba(tb))

    cash = Image.new("RGBA", (32, 32), (0, 0, 0, 0))
    cdr = ImageDraw.Draw(cash)
    cdr.ellipse((2, 2, 29, 29), fill=(22, 78, 38, 255), outline=(112, 238, 134, 255), width=2)
    cdr.text((16, 16), "$", font=load_font(20, bold=True), fill=(195, 255, 205, 255), anchor="mm")
    add("Cash", pil_to_rgba(cash))

    # Frames & Borders
    for nm, w, h in [
        ("FrameT", 32, 8), ("FrameB", 32, 8), ("FrameL", 8, 32), ("FrameR", 8, 32),
        ("FrameCornerUL", 12, 12), ("FrameCornerUR", 12, 12),
        ("FrameCornerLL", 12, 12), ("FrameCornerLR", 12, 12),
        ("FrameCornerHorizontal", 24, 8), ("FrameCornerVertical", 8, 24),
        ("BorderCornerUL", 12, 12), ("BorderCornerUR", 12, 12),
        ("BorderCornerLL", 12, 12), ("BorderCornerLR", 12, 12),
        ("BorderTop", 32, 6), ("BorderBottom", 32, 6),
        ("BorderLeft", 6, 32), ("BorderRight", 6, 32),
        ("BorderTopShort", 16, 6), ("BorderBottomShort", 16, 6),
        ("BorderLeftShort", 6, 16), ("BorderRightShort", 6, 16),
    ]:
        is_border = nm.startswith("Border")
        add(nm, _bevel_rect(w, h, slate if not is_border else (16, 22, 32, 230), amber if not is_border else slate_hi, slate_lo))

    # Helpbox
    add("Helpbox-top", _bevel_rect(32, 8, (14, 20, 30, 238), amber, (14, 20, 30, 238)))
    add("Helpbox-middle", _bevel_rect(32, 16, (14, 20, 30, 238), (14, 20, 30, 238), (14, 20, 30, 238)))
    add("Helpbox-bottom", _bevel_rect(32, 8, (14, 20, 30, 238), (14, 20, 30, 238), amber))

    # Control bar backdrop (used by ControlBarScheme ImagePart for all sides)
    cb_bg = Image.new("RGBA", (128, 64), (14, 19, 28, 236))
    cbdr = ImageDraw.Draw(cb_bg)
    for y in range(64):
        t = y / 63.0
        col = lerp_color((30, 42, 60), (12, 17, 26), t)
        cbdr.line((0, y, 127, y), fill=col + (236,))
    cbdr.line((0, 0, 127, 0), fill=(229, 169, 60, 220), width=2)
    cbdr.line((0, 1, 127, 1), fill=(255, 224, 132, 120), width=1)
    for x in range(0, 128, 16):
        cbdr.line((x, 4, x, 63), fill=(52, 70, 94, 90), width=1)
    for y in (20, 40, 63):
        cbdr.line((0, y, 127, y), fill=(52, 70, 94, 110), width=1)
    add("CB_Backdrop", pil_to_rgba(cb_bg))

    # MainMenuPulse, Cameo_push, Cameo_hilited
    pulse = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    pdr = ImageDraw.Draw(pulse)
    pdr.rectangle((0, 0, 63, 63), outline=(255, 206, 86, 210), width=4)
    pdr.rectangle((4, 4, 59, 59), outline=(255, 240, 170, 120), width=2)
    add("MainMenuPulse", pil_to_rgba(pulse))

    cp = Image.new("RGBA", (64, 64), (255, 208, 86, 56))
    ImageDraw.Draw(cp).rectangle((0, 0, 63, 63), outline=(255, 224, 120, 255), width=3)
    add("Cameo_push", pil_to_rgba(cp))

    ch = Image.new("RGBA", (64, 64), (255, 255, 255, 36))
    ImageDraw.Draw(ch).rectangle((0, 0, 63, 63), outline=(145, 210, 255, 255), width=3)
    add("Cameo_hilited", pil_to_rgba(ch))

    # HeroReticle
    hr = Image.new("RGBA", (32, 32), (0, 0, 0, 0))
    hdr = ImageDraw.Draw(hr)
    hdr.ellipse((3, 3, 28, 28), outline=(255, 214, 72, 255), width=2)
    hdr.line((16, 0, 16, 9), fill=(255, 214, 72, 255), width=2)
    hdr.line((16, 23, 16, 31), fill=(255, 214, 72, 255), width=2)
    hdr.line((0, 16, 9, 16), fill=(255, 214, 72, 255), width=2)
    hdr.line((23, 16, 31, 16), fill=(255, 214, 72, 255), width=2)
    add("HeroReticle", pil_to_rgba(hr))

    # Veterancy chevrons
    for idx, col in [(1, (206, 152, 72, 255)), (2, (208, 220, 236, 255)), (3, (255, 212, 68, 255))]:
        vi = Image.new("RGBA", (20, 20), (0, 0, 0, 0))
        vdr = ImageDraw.Draw(vi)
        if idx == 3:
            add(f"SCVeter{idx}", _draw_star_icon(20, 20, col, (255, 248, 205, 255)))
        else:
            for k in range(idx):
                yy = 4 + k * 6
                vdr.polygon([(2, yy + 5), (10, yy), (18, yy + 5), (18, yy + 8), (10, yy + 3), (2, yy + 8)], fill=col)
            add(f"SCVeter{idx}", pil_to_rgba(vi))

    # Ammo & pip dots
    add("SCPAmmoFull", _bevel_rect(10, 12, (248, 198, 62, 255), (255, 240, 175, 255), (84, 54, 12, 255)))
    add("SCPAmmoEmpty", _bevel_rect(10, 12, (36, 40, 48, 200), (76, 82, 92, 220), (14, 16, 20, 220)))
    add("SCPPipFull", _bevel_rect(8, 8, (82, 224, 112, 255), (188, 255, 200, 255), (18, 64, 28, 255)))
    add("SCPPipEmpty", _bevel_rect(8, 8, (40, 46, 56, 200), (78, 86, 98, 220), (12, 16, 22, 220)))

    # Gradient
    grad = Image.new("RGBA", (64, 64))
    gdr = ImageDraw.Draw(grad)
    for y in range(64):
        c = lerp_color((38, 52, 74), (14, 19, 28), y / 63.0)
        gdr.line((0, y, 63, y), fill=c + (235,))
    add("Gradient", pil_to_rgba(grad))

    # MapPreview & UnknownMap
    mp = Image.new("RGBA", (128, 128), (22, 30, 42, 255))
    mdr = ImageDraw.Draw(mp)
    for i in range(0, 128, 16):
        mdr.line((i, 0, i, 128), fill=(40, 56, 76, 255))
        mdr.line((0, i, 128, i), fill=(40, 56, 76, 255))
    mdr.rectangle((0, 0, 127, 127), outline=amber, width=2)
    add("MapPreview", pil_to_rgba(mp))

    um = mp.copy()
    udr = ImageDraw.Draw(um)
    udr.text((64, 64), "?", font=load_font(62, bold=True), fill=amber, anchor="mm")
    add("UnknownMap", pil_to_rgba(um))

    # Stars
    add("Star-Bronze", _draw_star_icon(24, 24, (192, 124, 62, 255), (235, 186, 130, 255)))
    add("Star-Silver", _draw_star_icon(24, 24, (196, 206, 220, 255), (242, 248, 255, 255)))
    add("Star-Gold", _draw_star_icon(24, 24, (248, 204, 64, 255), (255, 244, 196, 255)))
    add("RedYell_Star", _draw_star_icon(24, 24, (244, 96, 48, 255), (255, 228, 92, 255)))

    # Lobby / Status icons
    add("GameinfoRANDOM", _bevel_rect(28, 28, (32, 42, 58, 255), amber, slate_lo))
    dr_r = rgba_to_pil(sprites[-1][1])
    ImageDraw.Draw(dr_r).text((14, 14), "?", font=load_font(18, bold=True), fill=amber_hi, anchor="mm")
    sprites[-1] = ("GameinfoRANDOM", pil_to_rgba(dr_r))

    obs = Image.new("RGBA", (28, 28), (22, 32, 44, 255))
    odr = ImageDraw.Draw(obs)
    odr.ellipse((4, 8, 24, 20), outline=(140, 205, 255, 255), width=2)
    odr.ellipse((11, 11, 17, 17), fill=(140, 205, 255, 255))
    add("GameinfoOBSRVR", pil_to_rgba(obs))
    add("Observer", pil_to_rgba(obs))

    np_im = Image.new("RGBA", (24, 24), (0, 0, 0, 0))
    ImageDraw.Draw(np_im).ellipse((4, 4, 20, 20), fill=(72, 208, 108, 255), outline=(220, 255, 228, 255), width=2)
    add("NewPlayer", pil_to_rgba(np_im))

    for p_idx, (bars, col) in enumerate([(1, (226, 68, 56, 255)), (2, (240, 192, 56, 255)), (3, (68, 212, 98, 255))], start=1):
        pi = Image.new("RGBA", (20, 16), (0, 0, 0, 0))
        pdr2 = ImageDraw.Draw(pi)
        for b in range(3):
            bh = 4 + b * 4
            c = col if b < bars else (64, 70, 80, 180)
            pdr2.rectangle((2 + b * 6, 15 - bh, 6 + b * 6, 15), fill=c)
        add(f"Ping0{p_idx}", pil_to_rgba(pi))

    pw = Image.new("RGBA", (20, 20), (0, 0, 0, 0))
    pwdr = ImageDraw.Draw(pw)
    pwdr.arc((5, 2, 15, 12), 180, 360, fill=amber, width=2)
    pwdr.rectangle((3, 8, 17, 18), fill=amber, outline=(40, 30, 12, 255))
    add("Password", pil_to_rgba(pw))

    gs = _draw_star_icon(20, 20, (82, 222, 134, 255), (225, 255, 232, 255))
    add("GoodStatsIcon", gs)

    add("CustomMatch_selected", _bevel_rect(64, 24, (44, 62, 88, 255), amber_hi, (16, 22, 32, 255), border=2))
    add("CustomMatch_deselected", _bevel_rect(64, 24, (20, 26, 36, 255), slate_hi, slate_lo, border=1))

    add("GeneralsChallengeWinLoss", _bevel_rect(128, 32, (20, 28, 42, 235), amber, slate_lo, border=2))
    add("MutiPlayer_ScoreScreen", _bevel_rect(128, 32, (18, 24, 34, 235), amber, slate_lo, border=2))

    return sprites


def build_emblems_and_portraits(app_icon: Image.Image) -> Tuple[List[Tuple[str, ImageRGBA]], Dict[str, Image.Image]]:
    sprites: List[Tuple[str, ImageRGBA]] = []
    # App icon / LiberatedCommanderLogo / SNHacker2_L
    logo128 = pil_to_rgba(app_icon.resize((128, 128), Image.Resampling.LANCZOS))
    sprites.append(("LiberatedCommanderLogo", logo128))
    sprites.append(("SNHacker2_L", logo128))

    emblems: Dict[str, Image.Image] = {}
    for key, src_name, aliases in [
        ("Coalition", "emblem_coalition.png", ["Emblem_Coalition", "SAFactionLogoLg_US", "SAFactionLogo144_US", "ScoreScreen_Coalition"]),
        ("Syndicate", "emblem_syndicate.png", ["Emblem_Syndicate", "SNFactionLogoLg_China", "SNFactionLogo144_China", "ScoreScreen_Syndicate"]),
        ("Insurgents", "emblem_insurgents.png", ["Emblem_Insurgents", "SUFactionLogoLg_GLA", "SUFactionLogo144_GLA", "ScoreScreen_Insurgents"]),
    ]:
        im = Image.open(SRC_ART_DIR / src_name).convert("RGBA")
        emblems[key] = im
        for alias in aliases:
            sz = 144 if "144" in alias else 128
            resized = im.resize((sz, sz), Image.Resampling.LANCZOS)
            dr = ImageDraw.Draw(resized)
            dr.rectangle((0, 0, sz - 1, sz - 1), outline=(229, 169, 60, 210), width=2)
            sprites.append((alias, pil_to_rgba(resized)))

    for key, src_name in [
        ("Portrait_Coalition", "portrait_coalition.png"),
        ("Portrait_Syndicate", "portrait_syndicate.png"),
        ("Portrait_Insurgents", "portrait_insurgents.png"),
    ]:
        im = Image.open(SRC_ART_DIR / src_name).convert("RGBA").resize((128, 128), Image.Resampling.LANCZOS)
        dr = ImageDraw.Draw(im)
        dr.rectangle((0, 0, 127, 127), outline=(229, 169, 60, 235), width=2)
        sprites.append((key, pil_to_rgba(im)))

    return sprites, emblems


# ---------------------------------------------------------------------------
# 3D Model Skins, ZHCA Team-Color Skins, Engine Textures, Caustics, Particles
# ---------------------------------------------------------------------------

def _hull_skin(base: Tuple[int, int, int], trim: Tuple[int, int, int], seed: int, size: int = 256) -> Image.Image:
    fbm = periodic_fbm(size, size, seed=seed, octaves=(4, 8, 16, 32))
    im = Image.new("RGB", (size, size))
    px = im.load()
    for y in range(size):
        off = y * size
        for x in range(size):
            n = fbm[off + x]
            px[x, y] = lerp_color(
                (max(0, base[0] - 28), max(0, base[1] - 28), max(0, base[2] - 28)),
                (min(255, base[0] + 28), min(255, base[1] + 28), min(255, base[2] + 28)),
                n,
            )
    dr = ImageDraw.Draw(im)
    # Panel seams & rivets
    for p in range(0, size, 64):
        dr.line((0, p, size, p), fill=(max(0, base[0] - 48), max(0, base[1] - 48), max(0, base[2] - 48)), width=2)
        dr.line((p, 0, p, size), fill=(max(0, base[0] - 42), max(0, base[1] - 42), max(0, base[2] - 42)), width=1)
        for q in range(8, size, 32):
            dr.ellipse((q - 2, p + 4, q + 2, p + 8), fill=trim)
    return im


def generate_model_and_engine_textures(tex_dir: Path, terrains: Dict[str, Image.Image]) -> int:
    count = 0

    def save_rgb(name: str, im: Image.Image, bits: int = 24) -> None:
        nonlocal count
        pil_to_rgba(im).save_tga(tex_dir / name, bits=bits, flip_v=True)
        count += 1

    # Faction skins
    coa = _hull_skin((78, 114, 152), (170, 198, 224), seed=1001)
    syn = _hull_skin((108, 66, 62), (208, 168, 86), seed=1002)
    ins = _hull_skin((168, 138, 88), (222, 196, 136), seed=1003)
    save_rgb("tex_coa_hull.tga", coa)
    save_rgb("tex_syn_hull.tga", syn)
    save_rgb("tex_ins_hull.tga", ins)

    # ZHCA team-color skins (alpha = 112 in crisp team stripe bands)
    for fname, base_im in [("zhca_coa.tga", coa), ("zhca_syn.tga", syn), ("zhca_ins.tga", ins)]:
        rgba = pil_to_rgba(base_im)
        encode_zhca(
            rgba,
            mask_fn=lambda x, y, _c: (48 <= y < 88) or (168 <= y < 196) or (20 <= x < 44 and 104 <= y < 152),
            team_alpha=112,
            save_path=tex_dir / fname,
        )
        count += 1

    # Structural & material skins
    save_rgb("tex_concrete.tga", _hull_skin((148, 148, 144), (176, 176, 170), seed=1010))
    save_rgb("tex_metal_dark.tga", _hull_skin((54, 58, 66), (112, 118, 128), seed=1011))
    # Wood
    wood = Image.new("RGB", (256, 256))
    wfbm = periodic_fbm(256, 256, seed=1012, octaves=(4, 8, 16, 32))
    wpx = wood.load()
    for y in range(256):
        for x in range(256):
            grain = 0.5 + 0.5 * math.sin((x * 0.16 + wfbm[y * 256 + x] * 7.0) * 1.4)
            wpx[x, y] = lerp_color((88, 56, 32), (148, 102, 58), grain * 0.7 + wfbm[y * 256 + x] * 0.3)
    save_rgb("tex_wood.tga", wood)
    save_rgb("tex_rock.tga", terrains["rock"])

    # Dusk sky gradient with soft clouds (512x256)
    sky = build_gradient_rgb(512, 256, (20, 32, 62), (228, 138, 72))
    cfbm = periodic_fbm(512, 256, seed=1020, octaves=(4, 8, 16, 32))
    spx = sky.load()
    for y in range(256):
        vy = y / 255.0
        for x in range(512):
            c = cfbm[y * 512 + x]
            cloud = max(0.0, (c - 0.50) * 2.2) * (1.0 - abs(vy - 0.45) * 1.6)
            if cloud > 0.0:
                spx[x, y] = lerp_color(spx[x, y], (252, 212, 168), min(0.75, cloud))
    save_rgb("tex_sky.tga", sky)

    # Foliage textures (128x128 32-bit with alpha leaf clusters)
    for fname, c0, c1, seed in [
        ("tex_foliage_pine.tga", (24, 58, 34), (58, 108, 62), 1031),
        ("tex_foliage_palm.tga", (48, 92, 34), (104, 152, 60), 1032),
        ("tex_foliage_oak.tga", (36, 78, 32), (96, 146, 56), 1033),
    ]:
        fol = Image.new("RGBA", (128, 128), (0, 0, 0, 0))
        fdr = ImageDraw.Draw(fol)
        rng = random.Random(seed)
        for _ in range(95):
            lx = rng.randint(12, 116)
            ly = rng.randint(12, 116)
            rx = rng.randint(8, 22)
            ry = rng.randint(5, 16)
            dist = math.hypot(lx - 64, ly - 64)
            if dist < 56:
                c = lerp_color(c0, c1, rng.random())
                fdr.ellipse((lx - rx, ly - ry, lx + rx, ly + ry), fill=c + (255,))
        save_rgb(fname, fol, bits=32)

    # Muzzle flash (radial orange-white)
    def radial_sprite(sz: int, core, mid, edge, ring: bool = False) -> Image.Image:
        im = Image.new("RGBA", (sz, sz), (0, 0, 0, 0))
        px = im.load()
        half = (sz - 1) / 2.0
        for y in range(sz):
            for x in range(sz):
                r = math.hypot(x - half, y - half) / half
                if r > 1.0:
                    continue
                if ring:
                    a = max(0.0, 1.0 - abs(r - 0.72) / 0.24) ** 1.6
                    c = lerp_color(core[:3], mid[:3], min(1.0, abs(r - 0.72) * 3.0))
                    px[x, y] = c + (int(round(255 * a)),)
                else:
                    if r < 0.4:
                        t = r / 0.4
                        c = lerp_color(core[:3], mid[:3], t)
                        a = 1.0
                    else:
                        t = (r - 0.4) / 0.6
                        c = lerp_color(mid[:3], edge[:3], t)
                        a = max(0.0, 1.0 - t * t)
                    px[x, y] = c + (int(round(255 * a)),)
        return im

    save_rgb("tex_muzzle.tga", radial_sprite(64, (255, 255, 232), (255, 178, 52), (180, 48, 8)), bits=32)

    # Particle sprites (64x64 32-bit BGRA)
    save_rgb("fx_smoke.tga", radial_sprite(64, (132, 134, 140), (76, 78, 84), (36, 38, 42)), bits=32)
    save_rgb("fx_fire.tga", radial_sprite(64, (255, 248, 196), (255, 128, 28), (120, 22, 6)), bits=32)
    save_rgb("fx_spark.tga", radial_sprite(64, (255, 255, 240), (255, 210, 88), (220, 96, 16)), bits=32)
    save_rgb("fx_shockwave.tga", radial_sprite(64, (255, 236, 190), (220, 168, 92), (120, 82, 32), ring=True), bits=32)
    save_rgb("fx_chem.tga", radial_sprite(64, (186, 255, 128), (78, 198, 54), (24, 68, 18)), bits=32)
    save_rgb("fx_snow.tga", radial_sprite(64, (255, 255, 255), (228, 238, 252), (190, 212, 240)), bits=32)

    tracer = Image.new("RGBA", (64, 16), (0, 0, 0, 0))
    tdr = ImageDraw.Draw(tracer)
    for x in range(64):
        t = x / 63.0
        a = int(255 * (t ** 0.7))
        c = lerp_color((255, 138, 32), (255, 252, 210), t)
        tdr.line((x, 4, x, 11), fill=c + (a,))
    save_rgb("fx_tracer.tga", tracer, bits=32)

    # Hardcoded engine textures
    save_rgb("exmask_g.tga", radial_sprite(64, (255, 255, 255), (180, 180, 180), (0, 0, 0)), bits=32)
    save_rgb("TSMoonLarg.tga", radial_sprite(128, (242, 240, 224), (212, 210, 192), (160, 162, 152)), bits=32)

    # Water caustics (caust00..31 & caustS00..31, 64x64)
    base_noise = periodic_fbm(64, 64, seed=2001, octaves=(4, 8, 16))
    for i in range(32):
        phase = i / 32.0 * 2.0 * math.pi
        im = Image.new("RGB", (64, 64))
        px = im.load()
        for y in range(64):
            for x in range(64):
                n = base_noise[y * 64 + x]
                w1 = 0.5 + 0.5 * math.sin(phase + x * 0.28 + n * 5.0)
                w2 = 0.5 + 0.5 * math.cos(phase * 1.0 - y * 0.26 + n * 4.5)
                v = (w1 * w2) ** 1.4
                px[x, y] = lerp_color((24, 58, 92), (168, 228, 255), v)
        save_rgb(f"caust{i:02d}.tga", im)
        # caustS variant (slightly softer tint)
        sim = ImageEnhance.Brightness(im).enhance(0.88)
        save_rgb(f"caustS{i:02d}.tga", sim)

    # Noise & water textures
    noise_vals = periodic_fbm(128, 128, seed=2050, octaves=(4, 8, 16, 32, 64))
    noise_im = Image.new("RGB", (128, 128))
    npx = noise_im.load()
    for y in range(128):
        for x in range(128):
            g = int(noise_vals[y * 128 + x] * 255)
            npx[x, y] = (g, g, g)
    save_rgb("Noise0000.tga", noise_im)
    save_rgb("TSNoiseUrb.tga", noise_im)

    edge = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    edr = ImageDraw.Draw(edge)
    for y in range(64):
        a = int(255 * (1.0 - y / 63.0))
        edr.line((0, y, 63, y), fill=(210, 232, 248, a))
    save_rgb("TWAlphaEdge.tga", edge, bits=32)

    bubbles = Image.new("RGBA", (128, 128), (0, 0, 0, 0))
    bdr = ImageDraw.Draw(bubbles)
    rng = random.Random(2060)
    for _ in range(48):
        bx, by, br = rng.randint(6, 121), rng.randint(6, 121), rng.randint(2, 7)
        bdr.ellipse((bx - br, by - br, bx + br, by + br), outline=(225, 244, 255, 190), width=1)
    save_rgb("WaterSurfaceBubbles.tga", bubbles, bits=32)

    for wname, sz in [("wave1.tga", 64), ("wave2.tga", 64), ("wave256.tga", 256)]:
        wim = Image.new("RGBA", (sz, sz), (0, 0, 0, 0))
        wpx = wim.load()
        for y in range(sz):
            for x in range(sz):
                a = math.sin(y / sz * math.pi) ** 2
                s = 0.5 + 0.5 * math.sin(x / sz * 6.0 * math.pi + y * 0.15)
                wpx[x, y] = (198, 228, 248, int(220 * a * (0.4 + 0.6 * s)))
        save_rgb(wname, wim, bits=32)

    save_rgb("EXScorch01.tga", radial_sprite(128, (18, 16, 14), (38, 32, 26), (52, 46, 38)), bits=32)
    # Seamless bright soft cloud map (multiplied over terrain — must have NO black corners!)
    cloud_noise = periodic_fbm(128, 128, seed=2075, octaves=(4, 8, 16, 32))
    cloud_im = Image.new("RGB", (128, 128))
    cpx = cloud_im.load()
    for y in range(128):
        for x in range(128):
            v = cloud_noise[y * 128 + x]
            c = int(205 + 50 * v)
            cpx[x, y] = (c, c, min(255, c + 4))
    save_rgb("TSCloudMed.tga", cloud_im, bits=24)

    # Building foundation bibs
    bib = _hull_skin((136, 134, 128), (168, 166, 160), seed=2080, size=128)
    ImageDraw.Draw(bib).rectangle((2, 2, 125, 125), outline=(92, 90, 84), width=4)
    save_rgb("TBBib.tga", bib)

    rbib = Image.new("RGBA", (128, 128), (210, 44, 40, 148))
    ImageDraw.Draw(rbib).rectangle((2, 2, 125, 125), outline=(255, 92, 82, 235), width=4)
    save_rgb("TBRedBib.tga", rbib, bits=32)

    laser = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    lpx = laser.load()
    for y in range(64):
        d = abs(y - 31.5) / 31.5
        a = max(0.0, 1.0 - d * 1.4) ** 1.8
        c = lerp_color((255, 255, 245), (84, 188, 255), min(1.0, d * 1.8))
        for x in range(64):
            lpx[x, y] = c + (int(255 * a),)
    save_rgb("EXLaser.tga", laser, bits=32)

    # SHADOW_DECAL uses _PresetMultiplicativeShader (RGB multiplied onto terrain):
    # corners MUST be white (255,255,255) fading to soft dark-gray ellipse in center.
    shd = Image.new("RGB", (64, 64), (255, 255, 255))
    shpx = shd.load()
    half = 31.5
    for y in range(64):
        for x in range(64):
            r = math.hypot((x - half) / half, (y - half) / half)
            if r < 1.0:
                t = max(0.0, 1.0 - r * r)
                v = int(round(255 - 145 * (t ** 1.4)))
                shpx[x, y] = (v, v, min(255, v + 4))
    save_rgb("shadow.tga", shd, bits=24)
    save_rgb("shadows.tga", shd, bits=24)

    # Engine terrain alias textures (and road textures loaded from Art/Textures/)
    save_rgb("TXSnow04a.tga", terrains["snow"].resize((128, 128), Image.Resampling.LANCZOS))
    save_rgb("TMGras23a.tga", terrains["grass"].resize((128, 128), Image.Resampling.LANCZOS))
    save_rgb("TXAsph01a.tga", terrains["asphalt"].resize((128, 128), Image.Resampling.LANCZOS))
    save_rgb("terrain_urban_asphalt.tga", terrains["asphalt"])
    save_rgb("terrain_dirt.tga", terrains["dirt"])
    save_rgb("terrain_desert_rock.tga", terrains["rock"])

    # Shroud & Missing
    shroud = Image.new("RGBA", (256, 256), (0, 0, 0, 245))
    sdr = ImageDraw.Draw(shroud)
    sfbm = periodic_fbm(256, 256, seed=2090, octaves=(4, 8, 16))
    shpx = shroud.load()
    for y in range(256):
        for x in range(256):
            v = int(sfbm[y * 256 + x] * 14)
            shpx[x, y] = (v, v, v + 2, 240)
    save_rgb("shroud1024.tga", shroud, bits=32)

    miss = Image.new("RGB", (64, 64), (24, 24, 28))
    mdr = ImageDraw.Draw(miss)
    for y in range(0, 64, 16):
        for x in range(0, 64, 16):
            if ((x // 16) + (y // 16)) % 2 == 0:
                mdr.rectangle((x, y, x + 15, y + 15), fill=(210, 48, 185))
    save_rgb("missing.tga", miss)

    return count


# ---------------------------------------------------------------------------
# 48 Win32 Loose .ANI Cursors (matching roster.CURSOR_NAMES)
# ---------------------------------------------------------------------------

def _cursor_frame(kind: str, frame_idx: int, num_frames: int) -> Tuple[ImageRGBA, int, int]:
    sz = 32
    im = Image.new("RGBA", (sz, sz), (0, 0, 0, 0))
    dr = ImageDraw.Draw(im)
    phase = frame_idx / max(1, num_frames)
    pulse = int(round(math.sin(phase * 2.0 * math.pi) * 2.0))
    hx, hy = 16, 16

    amber = (244, 192, 68, 255)
    green = (82, 232, 112, 255)
    red = (238, 66, 56, 255)
    cyan = (96, 212, 255, 255)
    white = (245, 248, 252, 255)
    dark = (14, 18, 24, 255)

    def arrow(color=amber, outline=dark):
        pts = [(2, 2), (2, 22), (8, 17), (12, 26), (16, 24), (12, 15), (20, 15)]
        dr.polygon(pts, fill=color, outline=outline)
        dr.line((4, 5, 16, 14), fill=white, width=1)

    def crosshair(color=red, radius=9):
        r = radius + pulse
        dr.ellipse((16 - r, 16 - r, 16 + r, 16 + r), outline=dark, width=4)
        dr.ellipse((16 - r, 16 - r, 16 + r, 16 + r), outline=color, width=2)
        dr.line((16, 2, 16, 10), fill=color, width=2)
        dr.line((16, 22, 16, 30), fill=color, width=2)
        dr.line((2, 16, 10, 16), fill=color, width=2)
        dr.line((22, 16, 30, 16), fill=color, width=2)
        dr.ellipse((14, 14, 18, 18), fill=white)

    def red_x():
        dr.line((6, 6, 26, 26), fill=dark, width=7)
        dr.line((26, 6, 6, 26), fill=dark, width=7)
        dr.line((6, 6, 26, 26), fill=red, width=4)
        dr.line((26, 6, 6, 26), fill=red, width=4)

    if kind == "None":
        return pil_to_rgba(im), 0, 0
    elif kind in ("Normal", "Arrow", "Select"):
        arrow(amber if kind != "Select" else white)
        hx, hy = 2, 2
    elif kind == "Move":
        off = pulse
        dr.polygon([(16, 4 + off), (26, 14 + off), (21, 14 + off), (16, 9 + off), (11, 14 + off), (6, 14 + off)], fill=green, outline=dark)
        dr.polygon([(16, 14 + off), (26, 24 + off), (21, 24 + off), (16, 19 + off), (11, 24 + off), (6, 24 + off)], fill=green, outline=dark)
    elif kind in ("AttackMove",):
        crosshair(red, 8)
        dr.polygon([(16, 2), (21, 8), (11, 8)], fill=amber)
    elif kind in ("Target", "AttackObj", "ForceAttackObj", "ForceAttackGround", "LaserGuidedMissiles", "SnipeVehicle", "ParticleUplinkCannon"):
        col = cyan if "Laser" in kind or "Particle" in kind else red
        crosshair(col, 9)
    elif kind in ("Build", "ResumeConstruction"):
        dr.rectangle((6, 18, 26, 26), fill=amber, outline=dark, width=2)
        dr.line((10 + pulse, 18, 20, 6), fill=white, width=4)
        dr.rectangle((14, 4, 26, 12), fill=green if kind == "Build" else cyan, outline=dark)
        hx, hy = 16, 20
    elif "Invalid" in kind or kind == "OutRange":
        red_x()
    elif kind in ("CaptureBuilding", "Defector"):
        dr.line((9, 5, 9, 28), fill=white, width=3)
        dr.polygon([(10, 6), (26, 10 + pulse), (10, 17)], fill=amber if kind == "CaptureBuilding" else cyan, outline=dark)
        hx, hy = 9, 28
    elif kind in ("DoRepair", "GetRepaired", "GetHealed"):
        col = green if "Heal" in kind else cyan
        dr.line((8, 24, 22, 10), fill=dark, width=7)
        dr.line((8, 24, 22, 10), fill=col, width=4)
        dr.ellipse((17, 5, 27, 15), fill=col, outline=dark)
        if kind == "GetHealed":
            dr.rectangle((13, 6, 19, 26), fill=green, outline=dark)
            dr.rectangle((6, 13, 26, 19), fill=green, outline=dark)
    elif kind in ("EnterFriendly", "EnterAggressive", "Dock"):
        col = red if "Aggressive" in kind else green
        dr.rectangle((6, 8, 26, 24), outline=col, width=2)
        dr.polygon([(10 + pulse, 16), (20 + pulse, 10), (20 + pulse, 22)], fill=col)
    elif kind in ("SetRallyPoint", "Waypoint"):
        dr.ellipse((8 - pulse // 2, 8 - pulse // 2, 24 + pulse // 2, 24 + pulse // 2), outline=cyan, width=2)
        dr.line((16, 4, 16, 20), fill=amber, width=3)
        dr.polygon([(16, 4), (26, 9), (16, 14)], fill=amber)
    elif kind == "PlaceBeacon":
        dr.ellipse((7 - pulse, 18, 25 + pulse, 28), outline=amber, width=2)
        dr.line((16, 5, 16, 22), fill=amber, width=3)
        dr.ellipse((12, 4, 20, 12), fill=white, outline=amber)
    elif kind in ("FireFlame", "FireBomb", "PlaceRemoteCharge", "PlaceTimedCharge", "TankHunterTNTAttack", "StabAttack"):
        crosshair((255, 128, 32, 255), 8)
        dr.ellipse((11, 11, 21, 21), fill=(255, 188, 62, 255))
    elif kind in ("Hack", "DisguiseAsVehicle"):
        dr.rectangle((5, 7, 27, 25), fill=(18, 32, 24, 220), outline=green, width=2)
        dr.line((9, 13, 19, 13), fill=green, width=2)
        dr.line((9, 19, 23, 19), fill=cyan, width=2)
    elif kind == "Scroll":
        dr.polygon([(16, 3), (21, 9), (11, 9)], fill=amber)
        dr.polygon([(16, 29), (21, 23), (11, 23)], fill=amber)
        dr.polygon([(3, 16), (9, 11), (9, 21)], fill=amber)
        dr.polygon([(29, 16), (23, 11), (23, 21)], fill=amber)
    elif kind.startswith("Scroll") and kind[-1].isdigit():
        idx = int(kind[-1])
        # 8 compass directions starting at 0 = North, rotating clockwise 45 deg
        ang = math.radians(-90 + idx * 45)
        cos_a, sin_a = math.cos(ang), math.sin(ang)
        def rot(px, py):
            return (16 + px * cos_a - py * sin_a, 16 + px * sin_a + py * cos_a)
        pts = [rot(12, 0), rot(1, -9), rot(1, -3), rot(-10, -3), rot(-10, 3), rot(1, 3), rot(1, 9)]
        dr.polygon(pts, fill=amber, outline=dark)
    else:
        arrow(amber)
        hx, hy = 2, 2

    return pil_to_rgba(im), hx, hy


def generate_cursors(cursor_dir: Path) -> int:
    cursor_dir.mkdir(parents=True, exist_ok=True)
    animated = {
        "Move", "AttackMove", "Target", "AttackObj", "ForceAttackObj", "ForceAttackGround",
        "Build", "CaptureBuilding", "PlaceBeacon", "SetRallyPoint", "Waypoint",
        "DoRepair", "LaserGuidedMissiles", "ParticleUplinkCannon", "EnterFriendly", "EnterAggressive",
    }
    for name in roster.CURSOR_NAMES:
        n_frames = 4 if name in animated else 1
        frames = []
        hx = hy = 0
        for fi in range(n_frames):
            f_img, hx, hy = _cursor_frame(name, fi, n_frames)
            frames.append(f_img)
        write_ani(cursor_dir / f"{name}.ANI", frames, hotspot_x=hx, hotspot_y=hy, jiffies=8)
    return len(roster.CURSOR_NAMES)


# ---------------------------------------------------------------------------
# Main Orchestrator
# ---------------------------------------------------------------------------

def generate_all(out_dir: Path, update_icon: bool = False) -> Dict[str, int]:
    tex_dir = out_dir / "Art" / "Textures"
    terrain_dir = out_dir / "Art" / "Terrain"
    mi_512_dir = out_dir / "Data" / "INI" / "MappedImages" / "TextureSize_512"
    mi_hand_dir = out_dir / "Data" / "INI" / "MappedImages" / "HandCreated"
    cursor_dir = out_dir / "data" / "cursors"
    for d in (tex_dir, terrain_dir, mi_512_dir, mi_hand_dir, cursor_dir):
        d.mkdir(parents=True, exist_ok=True)

    # 1. App Icon + Splash BMP
    app_icon = generate_app_icon(512)
    if update_icon:
        pil_to_rgba(app_icon).save_ico(DEFAULT_ICON_PATH, sizes=(16, 32, 48, 64, 256))

    title_src = Image.open(SRC_ART_DIR / "title_screen.png")
    generate_splash_bmp(title_src, out_dir / "Install_Final.bmp")

    # 2. Full-screen raw textures (TitleScreen & 3 Load Screens)
    screen_entries: List[Dict[str, object]] = []
    title_tga = crop_fill(title_src.convert("RGB"), 1024, 512)
    pil_to_rgba(title_tga).save_tga(tex_dir / "TitleScreen.tga", bits=24, flip_v=True)
    screen_entries.append({
        "name": "TitleScreen",
        "texture": "TitleScreen.tga",
        "texture_width": 1024,
        "texture_height": 512,
        "left": 0, "top": 0, "right": 1024, "bottom": 512,
        "status": "NONE",
    })

    for src_file, tga_name, aliases in [
        ("load_coalition.png", "LoadScreen_Coalition.tga", ["LoadScreen_Coalition", "MissionLoad_USA"]),
        ("load_syndicate.png", "LoadScreen_Syndicate.tga", ["LoadScreen_Syndicate", "MissionLoad_China"]),
        ("load_insurgents.png", "LoadScreen_Insurgents.tga", ["LoadScreen_Insurgents", "MissionLoad_GLA"]),
    ]:
        lim = crop_fill(Image.open(SRC_ART_DIR / src_file).convert("RGB"), 1024, 512)
        pil_to_rgba(lim).save_tga(tex_dir / tga_name, bits=24, flip_v=True)
        for alias in aliases:
            screen_entries.append({
                "name": alias,
                "texture": tga_name,
                "texture_width": 1024,
                "texture_height": 512,
                "left": 0, "top": 0, "right": 1024, "bottom": 512,
                "status": "NONE",
            })

    (mi_hand_dir / "LiberatedCommanderScreens.ini").write_text(
        "; LiberatedCommander — HandCreated full-screen MappedImages\n\n"
        + format_mapped_images_ini(screen_entries),
        encoding="utf-8",
    )

    # 3. Seamless 256x256 terrain tiles
    terrains = generate_terrains(terrain_dir)

    # 4. Cameos (16 sliced from AI sheet + procedural for all remaining roster items & shared)
    cameo_map: Dict[str, ImageRGBA] = slice_insurgent_cameos()
    for b in roster.BUILDINGS:
        if b.cameo not in cameo_map:
            cameo_map[b.cameo] = make_cameo(b.shape, b.side)
    for u in roster.UNITS:
        if u.cameo not in cameo_map:
            cameo_map[u.cameo] = make_cameo(u.shape, u.side)
    for up in roster.UPGRADES:
        if up.cameo not in cameo_map:
            key = up.cameo.replace("Cam_SH_", "").lower()
            cameo_map[up.cameo] = make_cameo(key, up.side)
    for sp in roster.SPECIAL_POWERS:
        if sp.cameo not in cameo_map:
            key = sp.cameo.replace("Cam_SH_", "").lower()
            cameo_map[sp.cameo] = make_cameo(key, "Shared")

    extra_shared = [
        ("Cam_SH_Flag", "flag"), ("Cam_SH_Crate", "crate"), ("Cam_SH_Shield", "shield"),
        ("Cam_SH_EMP", "emp"), ("Cam_SH_Star", "star"), ("Cam_SH_Ammo", "ammo"),
        ("Cam_SH_Wrench", "wrench"), ("Cam_SH_Air", "air"), ("Cam_SH_Para", "para"),
        ("Cam_SH_Radar", "radar"), ("Cam_SH_Arty", "arty"), ("Cam_SH_Mine", "mine"),
        ("Cam_SH_Ambush", "ambush"), ("Cam_SH_Sell", "sell"), ("Cam_SH_Stop", "stop"),
        ("Cam_SH_AttackMove", "attack_move"), ("Cam_SH_Guard", "guard"),
        ("Cam_SH_Beacon", "beacon"), ("Cam_SH_Rally", "beacon"),
        ("Cam_SH_Cancel", "cancel"), ("Cam_SH_Repair", "wrench"),
    ]
    for cname, shape in extra_shared:
        if cname not in cameo_map:
            cameo_map[cname] = make_cameo(shape, "Shared")

    # 5. UI chrome, emblems, portraits
    ui_sprites = build_ui_sprites()
    emblem_sprites, _ = build_emblems_and_portraits(app_icon)

    all_entries: List[Dict[str, object]] = []
    atlas_files: List[str] = []

    e_cam, f_cam = auto_pack_atlases(list(cameo_map.items()), "vg_atlas_cameos", tex_dir)
    all_entries.extend(e_cam)
    atlas_files.extend(f_cam)

    e_ui, f_ui = auto_pack_atlases(ui_sprites, "vg_atlas_ui", tex_dir)
    all_entries.extend(e_ui)
    atlas_files.extend(f_ui)

    e_emb, f_emb = auto_pack_atlases(emblem_sprites, "vg_atlas_emblems", tex_dir)
    all_entries.extend(e_emb)
    atlas_files.extend(f_emb)

    (mi_512_dir / "LiberatedCommanderUI.ini").write_text(
        "; LiberatedCommander — 512x512 MappedImage Atlases\n\n"
        + format_mapped_images_ini(all_entries),
        encoding="utf-8",
    )

    # 6. 3D Model skins, ZHCA, engine hardcoded textures, caustics, particles
    num_model_tex = generate_model_and_engine_textures(tex_dir, terrains)

    # 7. 48 Win32 .ANI cursors
    num_cursors = generate_cursors(cursor_dir)

    return {
        "atlases": len(atlas_files),
        "mapped_images": len(all_entries) + len(screen_entries),
        "cameos": len(cameo_map),
        "terrains": len(terrains),
        "model_and_engine_textures": num_model_tex,
        "cursors": num_cursors,
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Generate LiberatedCommander textures, atlases, icon, splash, and cursors.")
    parser.add_argument("--out-dir", type=Path, required=True, help="Output root directory")
    parser.add_argument("--update-icon", action="store_true", help="Overwrite GeneralsMD/Code/Main/Generals.ico")
    args = parser.parse_args(argv)

    stats = generate_all(args.out_dir, update_icon=args.update_icon)
    print(f"[gen_textures] Generated into {args.out_dir}:")
    for k, v in stats.items():
        print(f"  {k}: {v}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
