# Spec Card `INC-P1-B` — Cursors, Batch Textures, Audio Events & Fonts/Licenses

## Scope & allowed files (STRICT — touch no other files)
1. `tools/asset_gen/export_godot/ani_exporter.py` (new — pure-stdlib Win32 RIFF ACON `.ANI` / `.CUR` 32-bpp decoder & cursor exporter).
2. `tools/asset_gen/export_godot/texture_exporter.py` (new — pure-stdlib batch TGA→PNG & `mapped_images.data` exporter).
3. `tools/asset_gen/export_godot/media_exporter.py` (new — pure-stdlib WAV/MP3 validator & verbatim copy, `audio_events.data` builder, DejaVu Sans `.ttf` & license exporter).
4. `tools/asset_gen/tests/godot_port/test_media_and_cursor_exporters.py` (new — pure-stdlib self-contained unit, roster, negative, determinism & watchdog DoS tests).
5. `scripts/ci_phase0.py` (add `"tools.asset_gen.tests.godot_port.test_media_and_cursor_exporters"` to `GODOT_PORT_TEST_MODULES`).

## NEVER-EDIT
- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `tools/asset_gen/formats/ani_writer.py`, `tools/asset_gen/export_godot/image_codecs.py`, `tools/asset_gen/export_godot/mapped_images.py`, `tools/asset_gen/textures/gen_textures.py`, `tools/asset_gen/ini/gen_ini_core.py`.

## Dependency, hygiene & security rules
- **Pure Python stdlib only** in production modules AND in `test_media_and_cursor_exporters.py`. **NO Pillow, NO `gen_textures` import, NO external media libs, NO subprocess in production code.** (`.github/workflows/godot-port.yml` runs Python 3.12 without Pillow.)
- SPDX header `# SPDX-License-Identifier: GPL-3.0-or-later` and pure LF (`\n`) line endings on all new Python files.
- **Zero skipped tests** in `tools/asset_gen/tests/godot_port/`. All tests generate fixtures into `tempfile.TemporaryDirectory()` (never rely on pre-existing `build/` or OS-installed fonts).
- Case-folded directory iteration (`sorted(d.iterdir(), key=lambda p: p.name.lower())`), never duplicate `glob("*.ANI") + glob("*.ani")` on NTFS; reject case-folded filename collisions.
- Canonical lowercase ASCII stems `[a-z0-9][a-z0-9_-]*` (`mapped_images.STEM_RE`), blocking Windows reserved device stems (`con`, `prn`, `aux`, `nul`, `com1..9`, `lpt1..9`), forward slashes `/` only, no `..`, no NUL bytes.
- Typed error normalization: `ani_exporter` raises only `AniExportError(ValueError)`; `texture_exporter` raises only `TextureExportError(ValueError)`; `media_exporter` raises only `MediaExportError(ValueError)`.
- Deterministic JSON: `sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False`, pure LF (`\n`).
- Zero forbidden trademarks (*Command & Conquer*, *C&C*, *Generals*, *Zero Hour*, *Electronic Arts*, *EA Games*) in exported `.data` files or license text.

## Clean-room engine & generator references
- `tools/asset_gen/formats/ani_writer.py` (RIFF ACON `.ANI` & 32-bpp BGRA `.CUR` XOR/AND layout).
- `tools/asset_gen/export_godot/image_codecs.py` (`decode_tga_bytes`, `encode_png_rgba`, `TgaDecodeError`).
- `tools/asset_gen/export_godot/mapped_images.py` (`parse_mapped_images`, `mapped_images_to_data_json`, `STEM_RE`, `RESERVED_DEVICE_STEMS`).
- `tools/asset_gen/godot_port/ini_reader.py` (`parse_ini`, `IniBlock`, `IniParseError`).
- `tools/asset_gen/ini/gen_ini_core.py` (`get_core_ini_files` — `AudioSettings.ini`, `SoundEffects.ini`, `Speech.ini`, `Eva.ini`, `Music.ini`, `MiscAudio.ini` + `Default/*`).
- `tools/asset_gen/audio/gen_music.py` (`TRACKS` kind lookup).
- `tools/asset_gen/roster.py` (`CURSOR_NAMES`).

## 1. `ani_exporter.py` contract
- Bounds caps checked before allocations: `MAX_ANI_BYTES = 8 * 1024 * 1024`, `MAX_ANI_FRAMES = 256`, `MAX_ANI_STEPS = 1024`, `MAX_CURSOR_DIM = 256`, `MAX_JIFFIES = 3600`, `MAX_CUR_ENTRIES = 64`.
- Frozen dataclasses: `DecodedCursorFrame(width, height, hotspot_x, hotspot_y, rgba)`, `DecodedAniCursor(width, height, jiffies, frames, sequence, step_jiffies)`.
- `decode_cur_bytes(raw)`: validates `ICONDIR` (reserved=0, type=2, count in `1..MAX_CUR_ENTRIES`), entry 0 dimensions (`0 -> 256`, `1..256`), hotspot inside `[0, w) x [0, h)`, `dib_offset`/`dib_size`, 40-byte `BITMAPINFOHEADER` (`planes=1`, `bit_count=32`, `compression=0`, `biWidth=w`, `biHeight=2*h`), exact XOR+AND sizes (`biSizeImage` if nonzero), bottom-up BGRA XOR to top-down RGBA preserving exact alpha when any XOR alpha byte is nonzero, otherwise deriving alpha from 1-bit AND mask (`bit=1 -> 0`, `bit=0 -> 255`).
- `decode_ani_bytes(raw)`: validates RIFF `ACON` header with exact `8 + riff_size == len(raw)`, strict-progress chunk walk, explicit duplicate rejection for `anih`/`rate`/`seq `/`LIST fram`, pre-cap frame bound inside loop, `anih` validation (`cb_size=36`, `planes=1`, `bit_count=32`, `jif_rate` in `1..MAX_JIFFIES`, `flags & AF_ICON != 0`), cross-validation of `num_frames`, `num_steps`, `AF_SEQUENCE`, `seq` indices, `rate` lengths, and uniform `(cx, cy)` frame dimensions.
- `read_ani_file(path)`: bounded read `MAX_ANI_BYTES + 1`, wrapping `(OSError, ValueError)` into `AniExportError`.
- `export_cursors(cursors_src_dir, assets_out, data_out, *, expected_names=None)`: writes `<assets_out>/cursors/<lower_stem>/frame_<idx>.png` and `<data_out>/cursors.data` (`schema_version`, `default_cursor`, sorted `cursors` list with `name`, `frames`, `fps = round(60.0 / jiffies, 6)`, `jiffies`, `step_jiffies`, `sequence`, `hotspot_x`, `hotspot_y`, `width`, `height`, `default_frame`). Returns deterministic manifest with SHA-256 digests.

## 2. `texture_exporter.py` contract
- Bounds caps: `MAX_TGA_FILE_BYTES = 64 * 1024 * 1024`, `MAX_INI_FILE_BYTES = 16 * 1024 * 1024`.
- `export_tga_directory(src_dir, dst_dir, *, max_file_bytes=MAX_TGA_FILE_BYTES)`: decodes all `*.tga` via `image_codecs.decode_tga_bytes`, encodes canonical PNG via `image_codecs.encode_png_rgba` to `<dst_dir>/<lower_stem>.png`, checks canonical stems & case-folded collisions, returns `{png_name: {width, height, sha256, source}}`.
- `export_textures_and_mapped_images(assets_in, assets_out, data_out)`: exports `Art/Textures` → `<assets_out>/textures` and `Art/Terrain` → `<assets_out>/terrain`, parses all `Data/INI/MappedImages/**/*.ini` via `mapped_images.parse_mapped_images` validated against actual exported texture dimensions, rejects duplicate `MappedImage` names across files, writes `<data_out>/mapped_images.data` via `mapped_images_to_data_json`. Returns deterministic summary dict.

## 3. `media_exporter.py` contract
- Bounds caps: `MAX_AUDIO_FILE_BYTES = 32 * 1024 * 1024`, `MAX_FONT_FILE_BYTES = 16 * 1024 * 1024`.
- `validate_wav_bytes(raw)`: validates RIFF `WAVE` framing (`len >= 44`, `riff_size >= 36`, `8 + riff_size <= len(raw)`), strict-progress chunk walk requiring `fmt ` (>=16B, PCM tag 1, channels 1..2, sample_rate > 0, bits in `(8, 16, 24, 32)`) and `data` chunk.
- `validate_mp3_bytes(raw)`: validates either ID3v2 header (10B, syncsafe size `< len(raw)`) or MPEG frame sync (`0xFF`, `byte1 & 0xE0 == 0xE0`).
- `export_audio_assets(assets_in, assets_out)`: validates & verbatim-copies `Data/Audio/Sounds/*.wav` (`vo_*` → `audio/voices/`, others → `audio/sfx/`), `Data/Audio/Speech/English/*.wav` → `audio/speech/`, `Data/Audio/Tracks/*.mp3` → `audio/music/` with lowercase canonical stems and case-collision rejection.
- `build_audio_events_data(ini_files=None, available_audio_files=None)` & `export_audio_events(data_out, *, ini_files=None, available_audio_files=None)`: parses all 6 audio INIs (plus defaults) via `ini_reader.parse_ini` into canonical `audio_events.data` (`schema_version`, `settings`, `sound_effects`, `speech`, `eva`, `music`, `misc_audio`), rejecting case-variant duplicate keys, non-ASCII digits, duplicate event names, broken `eva -> speech` refs, broken `misc_audio -> sound_effects` refs, and missing `available_audio_files` refs.
- `validate_ttf_bytes(raw)` & `export_fonts_and_licenses(assets_out, licenses_out, *, font_search_dirs=None, license_source=None, require_all_fonts=False)`: validates SFNT magic (`\x00\x01\x00\x00`, `OTTO`, `true`) and table directory bounds, copies DejaVu Sans fonts (`DejaVuSans.ttf` required; Bold and Mono when present or when `require_all_fonts=True`) to `<assets_out>/fonts/`, and writes pure-LF UTF-8 `<licenses_out>/LICENSE-DejaVu.txt` (from validated `license_source` or embedded `DEJAVU_LICENSE_TEXT`).
