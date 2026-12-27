# LiberatedCommander

**LiberatedCommander** is an independent, clean-room, open-source 3D real-time strategy game built on the GPLv3-licensed RTS engine originally released by Electronic Arts Inc. and modernized by TheSuperHackers.

Repository: <https://github.com/YehonatanVishna/LiberatedCommander>

It runs **completely standalone with zero original retail game assets required**, featuring:

- **Open-source audio backend**: [miniaudio](https://github.com/mackron/miniaudio) (MIT-0 / Public Domain) replaces the proprietary Miles Sound System (`RTS_BUILD_OPTION_MINIAUDIO=ON` by default).
- **Clean-room original assets**: Procedurally synthesized 3D models (`.w3d`), textures/atlases (`.tga`), UI layouts (`.wnd`), cursors (`.ani`), localization (`.str`/`.csf`), sound effects, music, skirmish AI scripts (`.scb`), and maps licensed under **CC-BY-SA 4.0** (see [ASSETS_LICENSE.md](ASSETS_LICENSE.md)).
- **Independent identity**: Standalone executable (`liberatedcommander.exe`), dedicated window title, splash screen, registry key (`SOFTWARE\LiberatedCommander`), instance GUID, and user data directory (`LiberatedCommander Data`).

## Content Overview

- **3 Playable Factions**: **Allied Coalition**, **Iron Syndicate**, and **Desert Insurgents**
- **Roster**: 32 buildings, 39 units, 35 weapons, 14 upgrades, 12 sciences, 11 special powers, 20 world objects, 48 animated cursors, and 6 terrain sets
- **Maps**: 5 balanced Skirmish/Multiplayer maps (`Dustbowl_Valley`, `Emerald_Crossing`, `Frostline_Ridge`, `Iron_Metropolis`, `Six_Peaks_Basin`) plus the animated 3D Main Menu diorama (`ShellMapLiberatedCommander`)
- **Complete UI & Audio**: 50 `.wnd` menu/HUD layouts and 144 synthesized audio/music tracks packed into 5 standalone `BIGF` archives

## Building

### 1. Generate Clean-Room Assets

```bash
python3 tools/asset_gen/build_all.py
python3 -m unittest discover -s tools/asset_gen/tests -v
```

This outputs loose assets to `build/liberatedcommander_assets/` and the standalone distribution bundle (`*.big`, `data/cursors/*.ANI`, `Install_Final.bmp`) to `build/liberatedcommander_dist/`.

### 2. Build the Engine

#### MinGW-w64 (32-bit Windows cross-compile)

```bash
cmake --preset mingw-w64-i686 \
  -DRTS_BUILD_OPTION_MINIAUDIO=ON \
  -DRTS_BUILD_ZEROHOUR=ON \
  -DRTS_BUILD_GENERALS=OFF
cmake --build build/mingw-w64-i686 --target z_generals -j$(nproc)
```

The resulting executable is `build/mingw-w64-i686/GeneralsMD/liberatedcommander.exe`.

#### Windows (Visual Studio 2022)

```bash
cmake --preset win32 -DRTS_BUILD_OPTION_MINIAUDIO=ON
cmake --build build/win32 --config Release --target z_generals
```

### 3. Self-Contained Flatpak (Linux via Proton)

After generating `build/liberatedcommander_dist/`:

```bash
flatpak run org.flatpak.Builder --user --install --force-clean \
  --state-dir=build/.flatpak-builder build/flatpak-build \
  flatpak/io.github.yehonatanvishna.LiberatedCommander.yml
```

Run standalone (no retail files needed):

```bash
flatpak run io.github.yehonatanvishna.LiberatedCommander --check
flatpak run io.github.yehonatanvishna.LiberatedCommander
```

### Runtime Flags

- `-nologo` / `-quickstart`: Skip the in-engine **LiberatedCommander** splash screen immediately.
- `-win`: Launch in windowed mode.
- `-xres <W> -yres <H>`: Set display resolution (e.g. `-xres 1280 -yres 720`).

## Licensing & Legal Disclaimer

- **Source code**: Licensed under the **GNU General Public License v3.0 or later (GPL-3.0-or-later)**. See [LICENSE.md](LICENSE.md) for the full text.
- **Original assets**: Licensed under **Creative Commons Attribution-ShareAlike 4.0 (CC-BY-SA 4.0)**. See [ASSETS_LICENSE.md](ASSETS_LICENSE.md).
- **Third-party audio**: `Dependencies/Miniaudio/miniaudio.h` is licensed under MIT-0 / Public Domain.

LiberatedCommander is an independent open-source project. Electronic Arts Inc. has not endorsed and does not support this product. All trademarks are the property of their respective owners.
