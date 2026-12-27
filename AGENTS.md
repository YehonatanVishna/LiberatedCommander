# AGENTS.md — Developer Guide for Future Agents

This guide documents **LiberatedCommander** (`https://github.com/YehonatanVishna/LiberatedCommander`) for AI coding agents and human contributors.

## 1. Project Overview & Non-Negotiable Legal Rules

**LiberatedCommander** is an independent, clean-room, standalone open-source 3D real-time strategy game built on the GPLv3-licensed engine originally from `TheSuperHackers/GeneralsGameCode`. It requires **zero original retail game assets** and **zero proprietary runtime DLLs (`mss32.dll`, `binkw32.dll`)**.

- **Strict clean-room rule:** NEVER inspect, read, copy, decompile, or reference any original proprietary EA game files. Derive all format details strictly from this repository's open-source C++ code and generate all assets independently.
- **GPLv3 §7 trademark compliance:**
  - Retain [`LICENSE.md`](LICENSE.md) verbatim (never edit it).
  - Do NOT use *"Command & Conquer"*, *"C&C"*, *"Generals"*, *"Zero Hour"*, *"Electronic Arts"*, or *"EA Games"* trademarks in user-facing UI strings, window titles, splash screens, icons, desktop/AppStream metadata, or user-data directories (`Documents/LiberatedCommander Data/`).
  - Internal engine identifiers, CMake flags (`-DRTS_BUILD_ZEROHOUR=ON`), source directory names (`GeneralsMD/`), and lookup keys (e.g. `GUI:Command&ConquerGenerals`) may remain for engine compatibility. Required copyright/attribution notices remain only in `LICENSE.md`, [`ASSETS_LICENSE.md`](ASSETS_LICENSE.md), and [`README.md`](README.md).
- **Licensing:**
  - Engine & tooling (`Core/`, `GeneralsMD/`, `tools/asset_gen/`): **GPL-3.0-or-later**
  - Original assets (`assets_src/`, built `.big` bundles): **CC-BY-SA 4.0** (see [`ASSETS_LICENSE.md`](ASSETS_LICENSE.md))
  - Audio backend (`Dependencies/Miniaudio/miniaudio.h`): **MIT-0 / Public Domain**

---

## 2. Repository Map

| Path | Purpose |
|---|---|
| `Core/`, `GeneralsMD/` | C++ game engine (CMake target `z_generals` → `liberatedcommander.exe`). |
| `Dependencies/Miniaudio/miniaudio.h` | Embedded MIT-0 audio library replacing Miles Sound System. |
| `Core/GameEngineDevice/Include/MiniaudioAudioDevice/MiniaudioAudioManager.h` | Miniaudio backend header (`#ifdef RTS_HAS_MINIAUDIO`). |
| `Core/GameEngineDevice/Source/MiniaudioAudioDevice/MiniaudioAudioManager.cpp` | Miniaudio backend implementation (`RTS_BUILD_OPTION_MINIAUDIO=ON`). |
| `assets_src/` | Original clean-room art source inputs. |
| `tools/asset_gen/roster.py` | Single source of truth for the game roster (3 factions, 32 buildings, 39 units, 35 weapons, 14 upgrades, 12 sciences, 11 special powers, 20 world objects, 48 cursors, 6 terrains). |
| `tools/asset_gen/build_all.py` | End-to-end pure-Python asset builder & `BIGF` packer (`--no-audio` for fast iteration). |
| `tools/asset_gen/formats/` | Binary format compilers: `w3d_writer.py`, `tga_writer.py`, `ani_writer.py`, `datachunk.py`, `map_writer.py`, `scb_writer.py`, `csf_writer.py`, `big_packer.py`. |
| `tools/asset_gen/audio/` | Synthesized SFX (`gen_sfx.py`), voices (`gen_voices.py`), music (`gen_music.py`). |
| `tools/asset_gen/models/` | Procedural 3D W3D models & animations (`mesh_primitives.py`, `gen_models.py`). |
| `tools/asset_gen/textures/` | Textures, 512×512 atlases, cursors, splash (`gen_textures.py`). |
| `tools/asset_gen/ui/` | Localization (`gen_strings.py`) and `.wnd` layout suite (`wnd_builder.py`, `gen_wnd.py`). |
| `tools/asset_gen/ini/` | Complete startup & object INI suite (`gen_ini.py`, `gen_ini_core.py`, `gen_ini_combat.py`, `gen_ini_objects.py`). |
| `tools/asset_gen/scripts/` | Skirmish/MP AI scripts (`gen_scb.py`). |
| `tools/asset_gen/maps/` | 5 balanced Skirmish/MP maps + `ShellMapLiberatedCommander` diorama + `MapCache.ini` (`gen_maps.py`). |
| `tools/asset_gen/tests/` | Automated tests (`test_formats.py`, `test_xrefs.py`, `test_gui_contracts.py`). |
| `flatpak/` | Self-contained Flatpak manifest (`io.github.yehonatanvishna.LiberatedCommander.yml`), `.desktop`, `.metainfo.xml`, launcher (`liberatedcommander.sh`), `ico2png.py` (supports embedded PNG + 24-bpp BMP ICOs), and `d3dx8d` shim (`d3dx8d.def`, `d3dx8d_shim.{c,s}`). |
| `build/` *(gitignored)* | `build/liberatedcommander_assets/` (loose outputs), `build/liberatedcommander_dist/` (5 `BIGF` archives + `data/cursors/*.ANI` + `Install_Final.bmp`), `build/liberatedcommander_run/` (local scratch run dir), `build/mingw-w64-i686/` (CMake build dir), `build/flatpak-build/`, `build/.flatpak-builder/`. |

### Git Remotes Convention
- `origin`: `https://github.com/YehonatanVishna/LiberatedCommander.git` (this fork)
- `upstream`: `https://github.com/TheSuperHackers/GeneralsGameCode` (upstream engine)

---

## 3. Standard Workflows & Commands

### Generate Clean-Room Assets
```bash
# Full build (includes audio synthesis)
python3 tools/asset_gen/build_all.py

# Fast iteration when audio has not changed (~3.8s)
python3 tools/asset_gen/build_all.py --no-audio
```
Outputs go to `build/liberatedcommander_assets/` and `build/liberatedcommander_dist/` (`DataLiberatedCommander.big`, `ArtLiberatedCommander.big`, `AudioLiberatedCommander.big`, `MapsLiberatedCommander.big`, `WindowLiberatedCommander.big`, `data/cursors/*.ANI`, `Install_Final.bmp`).

### Run Automated Test Suite (30 tests)
```bash
python3 -m unittest discover -s tools/asset_gen/tests -v
```
Always run this after editing anything under `tools/asset_gen/`, `GeneralsMD/` menu callbacks, `Core/CMakeLists.txt`, or `GameEngine.cpp`.

### Build Release `liberatedcommander.exe` (32-bit MinGW-w64 via Freedesktop SDK)
```bash
flatpak run --command=bash --filesystem="$PWD" org.freedesktop.Sdk//26.08 \
  -lc 'export PATH="/usr/lib/sdk/mingw-w64/bin:$PATH" && cmake --build build/mingw-w64-i686 --target z_generals -j$(nproc)'
```
Verify **zero** proprietary DLL imports (`mss32.dll`, `binkw32.dll` must not appear):
```bash
flatpak run --command=bash --filesystem="$PWD" org.freedesktop.Sdk//26.08 \
  -lc 'export PATH="/usr/lib/sdk/mingw-w64/bin:$PATH" && i686-w64-mingw32-objdump -p build/mingw-w64-i686/GeneralsMD/liberatedcommander.exe | grep -i "DLL Name"'
```

### Build, Install & Verify Self-Contained Flatpak
```bash
# Clean any stale rofiles FUSE mounts from an aborted build if needed
for m in build/.flatpak-builder/rofiles/rofiles-*; do
  [ -e "$m" ] && (fusermount -u "$m" 2>/dev/null || fusermount3 -u "$m" 2>/dev/null || true)
done

# Build & install (bundles build/liberatedcommander_dist/ into /app/share/liberatedcommander/)
flatpak run org.flatpak.Builder --user --install --force-clean --disable-rofiles-fuse \
  --state-dir=build/.flatpak-builder build/flatpak-build \
  flatpak/io.github.yehonatanvishna.LiberatedCommander.yml

# Verify bundle and launcher
flatpak run io.github.yehonatanvishna.LiberatedCommander --check
flatpak run io.github.yehonatanvishna.LiberatedCommander --version
flatpak run io.github.yehonatanvishna.LiberatedCommander -win -xres 1280 -yres 720 -nologo
```
Note: Rebuild `build/liberatedcommander_dist/` **before** building the Flatpak, because `io.github.yehonatanvishna.LiberatedCommander.yml` bundles `../build/liberatedcommander_dist`.

---

## 4. Critical Engine & Asset Pitfalls (Must-Know Gotchas)

1. **`DefaultThingTemplate` must set `Scale = 1.0`:**
   `ThingTemplate::ThingTemplate()` does not initialize `m_assetScale`, so omitting `Scale = 1.0` in `Default/Object.ini` collapses every 3D model to `(0, 0, 0)` (invisible units/buildings).
2. **`Default/GameData.ini` required fields:**
   Must define `PartitionCellSize = 40.0` (prevents divide-by-zero / empty shroud in `W3DShroud::init`), `CameraHeight = 280.0` (prevents underground camera), `MoveHintName = prop_beacon`, `TimeOfDay`, and `TerrainLighting*` / `TerrainObjectsLighting*`.
3. **Multiplicative shadow & cloud textures (`shadow.tga`, `TSCloudMed.tga`):**
   Both use multiplicative blending over terrain. Their corners/background **must be bright white opaque**, never black, or terrain gets covered in black rectangles/circles.
4. **Road textures dual location:**
   `W3DRoadBuffer` loads road textures (`terrain_urban_asphalt.tga`, `terrain_dirt.tga`, `terrain_desert_rock.tga`) from `Art/Textures/`, so keep copies there in addition to `Art/Terrain/`.
5. **`.wnd` UI event propagation, hover & drawing (enforced by `test_gui_contracts.py`):**
   - Nested `USER` containers swallow child gadget events if `SYSTEMCALLBACK = "[None]"`. `WndNode.add()` automatically assigns `PassSelectedButtonsToParentSystem` inside `MainMenu.wnd` (so `GWM_CREATE`/`GWM_DESTROY` are not re-forwarded) and `PassMessagesToParentSystem` elsewhere (so combo boxes, sliders, listboxes, etc. forward properly).
   - Every interactive gadget (`PUSHBUTTON`, `CHECKBOX`, `RADIOBUTTON`, `ENTRYFIELD`, `HORZSLIDER`, `VERTSLIDER`, `SCROLLLISTBOX`, `COMBOBOX`) must include `+MOUSETRACK` in `STYLE`.
   - Visible `USER` panels must use `W3DGameWinDefaultDraw`, never the no-op `GameWinDefaultDraw`.
   - Avoid `W3DShellMenuSchemeDraw` for full-screen menus that must scale cleanly across aspect ratios (use `W3DGameWinDefaultDraw` on the root panel).
6. **`WindowTransitions.ini` `FireOnce = Yes` on `MainMenu*` groups:**
   `GameWindowTransitionsHandler::update()` only clears `m_currentGroup` when `isFireOnce()` is `TRUE`. If any `MainMenu*` group uses `FireOnce = No`, hovering a button (triggering `MainMenuFaction*`) causes `setGroup()` to reverse and immediately hide the active `MapBorder*` submenu! Also ensure all `*MenuFromDiff` groups target `MainMenu.wnd:MapBorder`. Enforced by `test_mainmenu_transition_state_machine`.
7. **`MainMenuInit` frame-0 visibility:**
   Do NOT call `TheTransitionHandler->setGroup("MainMenuDefaultMenu")` on `FirstTimeRunningTheGame` inside `MainMenu.cpp`; `FlashTransition::init()` hides `MapBorder2` on frame 0 if the window is unfocused.
8. **Campaign IDs & string keys:**
   - `Campaign.ini` must use IDs `USA`, `China`, `GLA` (hardcoded in `MainMenu.cpp`).
   - `Generals.str` must define `GUI:Command&ConquerGenerals = ""` (with `GameEngine.cpp:updateWindowTitle()` fallbacks kept `L""`) and `Core/CMakeLists.txt` `PRODUCT_NAME` must remain `"LiberatedCommander"`.
   - All static `TheGameText->fetch(...)` menu keys plus dynamic `GUI:AntiAliasing0..3`, `Team:0..4`, and `Multiplayer.ini` `Color:*` keys must exist in `Generals.str` (enforced by `test_cpp_menu_strings_exist`).
9. **ShellMapLiberatedCommander:**
   Keep scenic non-income tech structures (`TechHospital`, `TechArtilleryPlatform`) instead of `TechOilDerrick` so `+$20` popups do not spam the title screen, and keep palm tree clusters clear of building footprints.
10. **Live testing hygiene (Linux / KDE Wayland):**
    - Always run `flatpak kill io.github.yehonatanvishna.LiberatedCommander 2>/dev/null || true` before and after automated tests so stale instances never hold the single-instance mutex.
    - **Do NOT use X11 `XTest`** on KDE Wayland — it triggers a blocking KDE Remote Control consent dialog. Instead, compile a small Win32 helper using `PostMessageA(hwnd, WM_MOUSEMOVE/WM_LBUTTONDOWN/WM_LBUTTONUP, ...)` and invoke it via `--proton-exec` with matching `--filesystem` and `--cwd` flags so `wineserver` can see the helper executable.
    - Wait ~2s after `spectacle -b -n -a -o ...` before checking the file on Wayland.
    - Never leave temporary diagnostic C++ probes in committed files.

---

## 5. Pre-Commit Checklist for Agents

1. Run `python3 -m unittest discover -s tools/asset_gen/tests -v` → **30/30 OK**.
2. Verify `git diff LICENSE.md` is **empty**.
3. If `tools/asset_gen/` or C++ changed, rebuild `build/liberatedcommander_dist/` (and `liberatedcommander.exe` + Flatpak as appropriate), check **0** `mss32.dll`/`binkw32.dll` imports, and check **0** new crash dumps in `~/Documents/LiberatedCommander Data/CrashDumps/`.
4. Verify no unintended EA / *Command & Conquer* / *C&C* / *Zero Hour* trademarks in user-facing diffs (`Generals.str`, `flatpak/*`, `Core/CMakeLists.txt`, `GameEngine.cpp:updateWindowTitle()`).
5. Confirm `git status --short` contains **no** `build/`, `*.log`, `DebugLogFile.txt`, `__pycache__/`, or temporary screenshot files, and no staged file exceeds 50 MB.
6. Push cleanly to `origin` (`https://github.com/YehonatanVishna/LiberatedCommander.git`) — never force-push over divergent history.
