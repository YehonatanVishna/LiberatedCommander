# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib synthetic asset-source fixture for the Phase 1 Godot exit gate.

Builds a complete `assets_in` tree accepted by `export_godot.py` without Pillow,
pre-existing `build/` outputs, OS fonts, or subprocesses.
"""

from __future__ import annotations

import base64
import struct
from pathlib import Path

from tools.asset_gen import roster
from tools.asset_gen.audio import gen_music, gen_sfx, gen_voices
from tools.asset_gen.export_godot import data_tables
from tools.asset_gen.formats import ani_writer, tga_writer
from tools.asset_gen.models import gen_models

ANIMATED_CURSORS = frozenset(
    {
        "Move",
        "AttackMove",
        "Target",
        "AttackObj",
        "ForceAttackObj",
        "ForceAttackGround",
        "Build",
        "CaptureBuilding",
        "PlaceBeacon",
        "SetRallyPoint",
        "Waypoint",
        "DoRepair",
        "LaserGuidedMissiles",
        "ParticleUplinkCannon",
        "EnterFriendly",
        "EnterAggressive",
    }
)

def _make_image(width: int, height: int, seed: int) -> tga_writer.ImageRGBA:
    buf = bytearray(width * height * 4)
    for y in range(height):
        for x in range(width):
            i = (y * width + x) * 4
            buf[i] = (x * 17 + y * 5 + seed * 13 + 7) & 0xFF
            buf[i + 1] = (x * 7 + y * 11 + seed * 29 + 19) & 0xFF
            buf[i + 2] = (x * 3 + y * 19 + seed * 41 + 31) & 0xFF
            buf[i + 3] = 255
    return tga_writer.ImageRGBA(width, height, buf)


def _write_tga(path: Path, width: int, height: int, seed: int, bits: int = 24) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    _make_image(width, height, seed).save_tga(path, bits=bits, flip_v=True)


def _make_pcm_wav(
    sample_rate: int = 22050,
    channels: int = 1,
    bits: int = 16,
    samples: int = 32,
) -> bytes:
    block_align = channels * (bits // 8)
    byte_rate = sample_rate * block_align
    data_size = samples * block_align
    fmt_payload = struct.pack("<HHIIHH", 1, channels, sample_rate, byte_rate, block_align, bits)
    data_payload = bytes((i * 17) & 0xFF for i in range(data_size))
    body = (
        b"WAVE"
        + b"fmt "
        + struct.pack("<I", len(fmt_payload))
        + fmt_payload
        + b"data"
        + struct.pack("<I", data_size)
        + data_payload
    )
    return b"RIFF" + struct.pack("<I", len(body)) + body


# 462-byte ID3v2 header + one complete MPEG-1 Layer III frame, taken from the
# clean-room generated Coalition_Ambient_01.mp3 output (valid for Godot's importer).
_MP3_FIXTURE_B64 = (
    "SUQzBAAAAAAAI1RTU0UAAAAPAAADTGF2ZjYzLjE2LjEwMAAAAAAAAAAAAAAA//uQRAAAAAAAAAAA"
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAASW5mbwAAAA8AAAR+AAdXLgACBQgKDRASFBcaHB8iJCcp"
    "Ky4xMzY5Oz1AQkVISk1PUlRXWlxfYmNmaWtucXN2eHp9gIOFiIqMj5KUl5qcnqGjpqmrrrGztbi7"
    "vcDDxMfKzM/S1NfZ297h4+bp6+3w8/X4+/0AAAAATGF2YzYzLjI0AAAAAAAAAAAAAAAAJATIAAAA"
    "AAAHVy7FniUvAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    "AAAAAAAA"
)


def _make_mp3_bytes(with_id3: bool = True) -> bytes:
    del with_id3
    return base64.b64decode(_MP3_FIXTURE_B64)


def _make_fake_sfnt(magic: bytes = b"\x00\x01\x00\x00", num_tables: int = 2) -> bytes:
    header = magic + struct.pack(">HHHH", num_tables, 32, 1, 0)
    entries = b"".join(
        struct.pack(">4sIII", f"tb{i:02d}".encode("ascii"), 0, 12 + num_tables * 16, 4)
        for i in range(num_tables)
    )
    return header + entries + b"\x00\x01\x02\x03"


def write_fixture_fonts(fonts_dir: Path) -> None:
    fonts_dir.mkdir(parents=True, exist_ok=True)
    (fonts_dir / "DejaVuSans.ttf").write_bytes(_make_fake_sfnt(b"\x00\x01\x00\x00"))
    (fonts_dir / "DejaVuSans-Bold.ttf").write_bytes(_make_fake_sfnt(b"OTTO"))
    (fonts_dir / "DejaVuSansMono.ttf").write_bytes(_make_fake_sfnt(b"true"))


def build_fixture_assets(assets_in: Path, fonts_dir: Path) -> None:
    """Create a full synthetic asset input tree and fixture fonts directory."""
    assets_in = Path(assets_in)
    fonts_dir = Path(fonts_dir)
    assets_in.mkdir(parents=True, exist_ok=True)
    gen_models.generate_all(assets_in)

    tables = data_tables.build_all_data_tables(w3d_dir=assets_in / "Art" / "W3D")
    mapped_names: set[str] = set()
    for button in tables["commands.data"]["command_buttons"].values():
        mapped_names.add(button["image"])
    for upgrade in tables["upgrades.data"]["upgrades"].values():
        mapped_names.add(upgrade["button_image"])
    for power in tables["powers.data"]["powers"].values():
        mapped_names.add(power["cameo"])
    for science in tables["sciences.data"]["sciences"].values():
        mapped_names.add(science["cameo"])
    for faction in tables["factions.data"]["factions"].values():
        for field in ("emblem_image", "load_image", "portrait_image", "score_image"):
            mapped_names.add(faction[field])
    # Real Phase 1 exports contain 200 mapped images; pad the synthetic fixture to
    # the same canonical 200-entry contract so lc-data loads it identically.
    filler_idx = 0
    while len(mapped_names) < 200:
        mapped_names.add(f"FixtureFiller{filler_idx:03d}")
        filler_idx += 1
    fx_tex_names = sorted({str(ps["texture"]) for ps in tables["fx.data"]["particle_systems"].values()})

    textures_dir = assets_in / "Art" / "Textures"
    terrain_dir = assets_in / "Art" / "Terrain"
    textures_dir.mkdir(parents=True, exist_ok=True)
    terrain_dir.mkdir(parents=True, exist_ok=True)
    for idx, fname in enumerate(gen_models.get_model_manifest()["textures"]):
        _write_tga(textures_dir / fname, 8, 8, seed=100 + idx, bits=32)
    for idx, png_name in enumerate(fx_tex_names):
        _write_tga(textures_dir / (png_name[:-4] + ".tga"), 8, 8, seed=200 + idx, bits=32)
    _write_tga(textures_dir / "ui_atlas.tga", 32, 32, seed=300, bits=24)
    for idx, (_tname, ttex, _tclass) in enumerate(roster.TERRAIN_TYPES):
        _write_tga(terrain_dir / ttex, 16, 16, seed=400 + idx, bits=24)

    mi_dir = assets_in / "Data" / "INI" / "MappedImages" / "Fixture"
    mi_dir.mkdir(parents=True, exist_ok=True)
    ini_lines: list[str] = []
    for mname in sorted(mapped_names):
        ini_lines.extend(
            [
                f"MappedImage {mname}",
                "  Texture = ui_atlas.tga",
                "  TextureWidth = 32",
                "  TextureHeight = 32",
                "  Coords = Left:0 Top:0 Right:32 Bottom:32",
                "  Status = NONE",
                "End",
                "",
            ]
        )
    (mi_dir / "fixture.ini").write_text("\n".join(ini_lines), encoding="utf-8", newline="\n")

    cursors_dir = assets_in / "Data" / "cursors"
    cursors_dir.mkdir(parents=True, exist_ok=True)
    for idx, cname in enumerate(roster.CURSOR_NAMES):
        n_frames = 4 if cname in ANIMATED_CURSORS else 1
        frames = [_make_image(8, 8, seed=500 + idx * 7 + fi) for fi in range(n_frames)]
        ani_writer.write_ani(
            cursors_dir / f"{cname}.ANI",
            frames,
            hotspot_x=1,
            hotspot_y=1,
            jiffies=8,
        )

    snd_dir = assets_in / "Data" / "Audio" / "Sounds"
    speech_dir = assets_in / "Data" / "Audio" / "Speech" / "English"
    tracks_dir = assets_in / "Data" / "Audio" / "Tracks"
    for directory in (snd_dir, speech_dir, tracks_dir):
        directory.mkdir(parents=True, exist_ok=True)
    for idx, name in enumerate(gen_sfx.SFX_GENERATORS.keys()):
        (snd_dir / f"{name}.wav").write_bytes(_make_pcm_wav(samples=2205 + (idx % 7)))
    for idx, (fac, arch, act) in enumerate(gen_voices.UNIT_LINES):
        (snd_dir / f"vo_{fac}_{arch}_{act}.wav").write_bytes(
            _make_pcm_wav(samples=2205 + (idx % 5))
        )
    for idx, (eva_id, _text) in enumerate(gen_voices.EVA_LINES):
        (speech_dir / f"{eva_id}.wav").write_bytes(_make_pcm_wav(samples=2205 + (idx % 9)))
    for idx, (fname, _kind, _fn) in enumerate(gen_music.TRACKS):
        (tracks_dir / fname).write_bytes(_make_mp3_bytes(with_id3=(idx % 2 == 0)))

    write_fixture_fonts(fonts_dir)
