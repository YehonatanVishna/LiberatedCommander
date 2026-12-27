# Spec Card `INC-C2` — TGA → PNG Codec & MappedImage `.data` Slice (Canary 2, Python)

## Scope & allowed files (STRICT — touch no other files)
- `tools/asset_gen/export_godot/__init__.py` (new: SPDX `GPL-3.0-or-later` comment + short package docstring only — do NOT re-export anything here unless needed by tests; tests import submodules directly)
- `tools/asset_gen/export_godot/image_codecs.py` (new)
- `tools/asset_gen/export_godot/mapped_images.py` (new)
- `tools/asset_gen/tests/godot_port/test_image_codecs_and_mapped_images.py` (new)

## NEVER-EDIT (hash-locked or pre-existing files)
- `tools/asset_gen/godot_port/gen_c2_oracles.py`, `docs/godot-port/oracles/inc_c2_oracles.json`, `docs/godot-port/LOCKED_ORACLES.json` (SHA-256 locked — checked by `review_guard`).
- `tools/asset_gen/formats/tga_writer.py` (reuse `ImageRGBA` and `img.to_png_bytes()`; never edit), `tools/asset_gen/godot_port/ini_reader.py`, all other existing files (`test_formats.py`, etc.).

## Dependency & test hygiene rules (CI enforced!)
- **Pure stdlib only** (`struct`, `zlib`, `re`, `json`, `typing`, `collections.abc`/`typing` `Mapping`/`Sequence`/`Optional`). May import `tga_writer` (`ImageRGBA` type + `.to_png_bytes()` only — **never call `tga_writer.load_image`** which shells out to ImageMagick!) and `ini_reader` from `tools.asset_gen.godot_port`.
- **NO Pillow (`PIL`) and NO ImageMagick / `subprocess`:** GitHub Actions CI installs only Python 3.12 (no Pillow, no ImageMagick). All tests must be 100% self-contained and use `tempfile.TemporaryDirectory()` for any file writes (`tga_writer.load_tga` takes a path — write TGA bytes into a temp file when cross-checking with `load_tga`; your own `decode_tga_bytes` works purely in memory on `bytes`).
- **ZERO skipped tests:** do NOT use `@unittest.skip`, `@skipIf`, `@skipUnless`, `self.skipTest`, or print the word `"skipped"` (CI asserts `"skipped" not in (stdout+stderr).lower()`).
- Stdlib `random` allowed in tests with fixed integer seeds (`random.Random(1234)`), never unseeded randomness.
- Exception hygiene: public decoder functions must raise **only** their typed error subclass (`TgaDecodeError` or `PngDecodeError`) on bad input — never leak `struct.error`, `IndexError`, `zlib.error`, `KeyError`, `OverflowError`, `MemoryError`, or plain `ValueError`. `MappedImage` functions must raise **only** `MappedImageError` (never raw `ini_reader.IniParseError`, `ValueError`, `TypeError`, or `KeyError`). Do NOT catch `MemoryError` to mask bugs — prevent oversized allocations via hard caps BEFORE allocating.

## Constants & exceptions
In `image_codecs.py`:
- `MAX_IMAGE_DIM: int = 16384`
- `MAX_IMAGE_PIXELS: int = 16_000_000` (max decoded pixel count — checked BEFORE any `bytearray(...)` allocation or decompress; caps RGBA buffer at 64 MB)
- `class TgaDecodeError(ValueError): ...`
- `class PngDecodeError(ValueError): ...`

In `mapped_images.py`:
- `class MappedImageError(ValueError): ...`
- `COORDS_RE = re.compile(r"\s*Left\s*:\s*(-?[0-9]{1,10})\s+Top\s*:\s*(-?[0-9]{1,10})\s+Right\s*:\s*(-?[0-9]{1,10})\s+Bottom\s*:\s*(-?[0-9]{1,10})\s*", re.IGNORECASE)` (**ASCII `[0-9]` only — never `\d` which accepts Unicode digits — AND `{1,10}` digit-count cap in the regex so `int(g)` is never called on >10-digit strings** per Rule 35!).
- `STEM_RE = re.compile(r"[a-z0-9][a-z0-9_-]*")`

## 1. `image_codecs.py` public functions & exact rules

Public signatures:
- `decode_tga_bytes(raw: bytes) -> ImageRGBA` (import `from tools.asset_gen.formats.tga_writer import ImageRGBA`)
- `encode_png_rgba(img: ImageRGBA) -> bytes` → returns `img.to_png_bytes()` (pure-Python filter-0, zlib level 6, color type 6 RGBA — deterministic byte-identical output across runs/platforms, zero metadata/timestamps).
- `tga_bytes_to_png_bytes(raw: bytes) -> bytes` → `encode_png_rgba(decode_tga_bytes(raw))`.
- `decode_png_rgba(raw: bytes) -> ImageRGBA`

### `decode_tga_bytes` rules (reference executable model: `independent_check_tga_rules` in `test_c2_oracle.py`):
- Input guard: if `not isinstance(raw, (bytes, bytearray))` raise `TgaDecodeError("expected bytes")`. Require `len(raw) >= 18` else `TgaDecodeError` (also wrap inner block with `try: ... except TgaDecodeError: raise except Exception`? **NEVER catch bare `Exception`** — catch explicit `(struct.error, IndexError, ValueError, OverflowError, ArithmeticError)` and normalize to `TgaDecodeError` after `except TgaDecodeError: raise`!).
- Header `<BBBHHBHHHHBB` unpack at offset 0 (`struct.unpack_from("<BBBHHBHHHHBB", raw, 0)`):
  - `id_len, cmap_type, img_type, _cm_first, _cm_len, _cm_bits, _ox, _oy, width, height, bpp, descriptor`
  - Require `cmap_type == 0`, `img_type in (2, 10)`, `bpp in (24, 32)` else `TgaDecodeError`.
  - Reject interleaved formats: `if (descriptor & 0xC0) != 0: raise TgaDecodeError(...)`.
  - Dimensions: require `1 <= width <= MAX_IMAGE_DIM`, `1 <= height <= MAX_IMAGE_DIM`, and `width * height <= MAX_IMAGE_PIXELS` (checked BEFORE computing `bytearray(width*height*4)`).
  - `bytes_pp = bpp // 8` (3 or 4), `pos = 18 + id_len`, `total_px = width * height`.
- Pixel coordinates for stream index `i` (`0 <= i < total_px`):
  - `fy, fx = divmod(i, width)`
  - Logical top-down `y = fy if (descriptor & 0x20) else (height - 1 - fy)` (bit `0x20` = top origin; clear = bottom origin flip).
  - Logical `x = (width - 1 - fx) if (descriptor & 0x10) else fx` (bit `0x10` = right-to-left origin — support it! Note legacy `tga_writer.load_tga` ignores `0x10`, so cross-check against `load_tga` ONLY when `not (descriptor & 0x10)`).
- Uncompressed (`img_type == 2`): pre-check `pos + total_px * bytes_pp <= len(raw)` before loop (if less → `TgaDecodeError("truncated uncompressed pixel data")` — `pos + total_px*bytes_pp` in Python int never overflows; negative `pos` impossible since `18 + id_len >= 18`). Then read each pixel from `pos` (`b, g, r` and `a` if 4 bpp else `255`) and write into preallocated `bytearray(total_px * 4)` at `di = (y * width + x) * 4`. Trailing bytes after pixel data are allowed (TGA 2.0 footer/extension area) — document in docstring.
- RLE (`img_type == 10`): **BEFORE allocating `bytearray(total_px * 4)`**, validate minimal possible RLE byte length so tiny 18-byte headers cannot trigger multi-MB allocations: require `pos <= len(raw)` and `len(raw) - pos >= ((total_px + 127) // 128) * (1 + bytes_pp)` (each RLE packet writes at most 128 pixels and costs at least `1 + bytes_pp` bytes — provably valid lower bound for all valid RLE streams; raise `TgaDecodeError("RLE stream too short for pixel count")` otherwise). Then allocate `bytearray(total_px * 4)` and loop `while i < total_px`:
  - If `pos >= len(raw)`: raise `TgaDecodeError("truncated RLE packet header")`. Read `pkt = raw[pos]; pos += 1`; `count = (pkt & 0x7F) + 1` (`1..128`).
  - If `i + count > total_px`: raise `TgaDecodeError("RLE packet overruns pixel count")` (BEFORE writing!).
  - RLE run (`pkt & 0x80`): require `pos + bytes_pp <= len(raw)`, read pixel `B,G,R[,A]`, advance `pos += bytes_pp`, repeat writing `count` pixels (each at mapped `(x, y)` for indices `i..i+count-1`, writing `out[di:di+4] = pixel_bytes`).
  - Raw packet (`not (pkt & 0x80)`): require `pos + count * bytes_pp <= len(raw)` before loop (prevents mid-packet truncation leak), write `count` pixels advancing `pos` by `bytes_pp` each.
  - Loop guaranteed to terminate in bounded iterations (`i` strictly increases by `count >= 1` each packet and capped at `total_px`).
- **Never** call `tga_writer.load_tga` inside `decode_tga_bytes` (that's legacy disk reader — our function works on in-memory bytes).

### `decode_png_rgba` rules (reference executable model: `independent_decode_png` in `test_c2_oracle.py` — matches it 1:1 and passes all locked positive and negative PNG cases):
- Input guard: `isinstance(raw, (bytes, bytearray))` else `PngDecodeError`. Signature must be `b"\x89PNG\r\n\x1a\n"` (8 bytes) and `len(raw) >= 8`.
- Parse chunk loop from `pos = 8` until `IEND`:
  - Need `pos + 12 <= len(raw)` (8 header + 4 CRC minimum) else `PngDecodeError("truncated chunk header")`.
  - `(length,) = struct.unpack_from(">I", raw, pos)`, `ctype = raw[pos + 4 : pos + 8]`. Validate `ctype` is exactly 4 ASCII alphabetic bytes (`len(ctype) == 4` guaranteed by slice if length checks pass — check `len(ctype) == 4` and `all((65 <= b <= 90) or (97 <= b <= 122) for b in ctype)`).
  - Compute `end_data = pos + 8 + length`, `end_chunk = end_data + 4`; require `end_chunk <= len(raw)` else `PngDecodeError("truncated chunk data")`. (Python ints never overflow — `length` is u32.)
  - **CRC32 verify on EVERY chunk** (including `IHDR`, `IDAT`, ancillary, and `IEND`): `stored_crc = struct.unpack_from(">I", raw, end_data)[0]`; if `(zlib.crc32(ctype + data) & 0xFFFFFFFF) != stored_crc` → `PngDecodeError("CRC mismatch")`. Advance `pos = end_chunk`.
  - First chunk must be `IHDR` (`seen_ihdr` flag — if not `seen_ihdr` and `ctype != b"IHDR"` raise `PngDecodeError("first chunk must be IHDR")`; if `length != 13` raise `PngDecodeError`). Unpack `>IIBBBBB` → `width, height, bit_depth, color_type, comp_m, filt_m, interlace`.
    - Validate `width > 0 and height > 0 and width <= MAX_IMAGE_DIM and height <= MAX_IMAGE_DIM and width * height <= MAX_IMAGE_PIXELS` (before any allocation); `bit_depth == 8`, `color_type in (2, 6)`, `comp_m == 0`, `filt_m == 0`, `interlace == 0` else `PngDecodeError`. Set `channels = 4 if color_type == 6 else 3`, `seen_ihdr = True`, continue.
  - After `IHDR`: any second `IHDR` → `PngDecodeError("duplicate IHDR")`.
    - `IEND`: require `length == 0` else `PngDecodeError`; set `seen_iend = True` and **`break`** (bytes after `IEND` are ignored per common PNG decoder practice — document in docstring).
    - `IDAT`: if `idat_closed` is True (a non-IDAT chunk already appeared after an earlier `IDAT`) raise `PngDecodeError("non-consecutive IDAT chunks")`; set `seen_idat = True`, append `data` to `idat_parts` list, continue.
    - `PLTE` (track `seen_plte` initialized `False` before chunk loop): validate PNG spec PLTE structure — if `seen_plte` (duplicate) OR `seen_idat` (after `IDAT`) OR `length == 0` OR `length % 3 != 0` OR `length > 768` → `PngDecodeError("invalid PLTE length or placement")`; else set `seen_plte = True` and `continue` (suggested palette contents ignored on truecolor color types 2/6 per PNG spec, only structure validated).
    - Other chunk: if `seen_idat` set `idat_closed = True`. If `ctype == b"tRNS"` → `PngDecodeError("unsupported tRNS transparency chunk")` (explicitly rejected on all color types — never silently drop transparency key). If critical chunk (`65 <= ctype[0] <= 90`) → `PngDecodeError(f"unsupported critical chunk {ctype!r}")` (`PLTE` and `IHDR`/`IDAT`/`IEND` already handled above). Other ancillary chunks (`ctype[0]` lowercase, not `tRNS`) are ignored (already CRC-verified).
  - After loop: require `seen_ihdr and seen_iend and seen_idat` (non-empty `idat_parts`) else `PngDecodeError("missing IHDR, IDAT, or IEND")`.
- Bounded inflate (bomb-safe):
  - `expected_raw_len = (width * channels + 1) * height` (bounded by `MAX_IMAGE_PIXELS` cap — max ~80 MB).
  - `d = zlib.decompressobj()`, `decomp = d.decompress(b"".join(idat_parts), expected_raw_len + 1)` inside `try ... except zlib.error as exc: raise PngDecodeError(...) from exc` (note `MemoryError` cannot happen because `max_length = expected_raw_len + 1` bounds output allocation!).
  - Require `len(decomp) == expected_raw_len and not d.unconsumed_tail and d.eof and not d.unused_data` else `PngDecodeError("decompressed scanline size or zlib stream mismatch")`. (This exact check is verified by `test_c2_oracle.independent_decode_png` against every positive and negative oracle PNG — copy its semantics precisely.)
- Un-filter scanlines:
  - `stride = width * channels`; `out = bytearray(width * height * channels)`; `prev = bytes(stride)`.
  - For `y` in `range(height)`: `off = y * (stride + 1)`, `ft = decomp[off]`; if `ft > 4` → `PngDecodeError("invalid PNG filter type")`. Copy `line = bytearray(decomp[off+1 : off+1+stride])` and for `x` in `range(stride)` compute:
    - `a = line[x - channels] if x >= channels else 0` (left already reconstructed in current scanline — in-place `line[x - channels]` ✓ matches reference!)
    - `b = prev[x]` (above from previous reconstructed row), `c = prev[x - channels] if x >= channels else 0` (upper-left)
    - `ft == 0`: `v` unchanged; `ft == 1`: `(v + a) & 0xFF`; `ft == 2`: `(v + b) & 0xFF`; `ft == 3`: `(v + ((a + b) // 2)) & 0xFF`; `ft == 4`: Paeth with exact tie order (`pa, pb, pc = abs(p-a), abs(p-b), abs(p-c)` where `p = a+b-c`; choose `a` if `pa <= pb and pa <= pc`, else `b` if `pb <= pc`, else `c`).
    - Write `line[x] = v`. Store into `out[y*stride : (y+1)*stride] = line`, `prev = bytes(line)`.
  - Color type 6 (`channels == 4`): `return ImageRGBA(width, height, out)`. Color type 2 (`channels == 3`): expand to RGBA `bytearray(width*height*4)` appending `alpha = 255` per pixel → `ImageRGBA(width, height, rgba_buf)`.
- Wrap entire parser in `try ... except PngDecodeError: raise except (struct.error, zlib.error, IndexError, ValueError, OverflowError, ArithmeticError) as exc: raise PngDecodeError(...) from exc` so no internal error ever leaks raw.

## 2. `mapped_images.py` public functions & exact rules

Public signatures:
- `parse_mapped_images(ini_text: str, available_textures: Optional[Mapping[str, Sequence[int]]] = None, texture_dir: str = "textures/") -> List[Dict[str, object]]`
- `mapped_images_to_data_json(entries: Sequence[Mapping[str, object]]) -> bytes`

### `parse_mapped_images` rules (post-Round-1 triage contract — matches updated `gen_c2_oracles.parse_mapped_images_ref` 1:1):
- Parse INI via Phase 0 `ini_reader.parse_ini(ini_text)` (`from tools.asset_gen.godot_port import ini_reader`) and select blocks **case-insensitively** by keyword: `mi_blocks = [b for b in blocks if b.type.lower() == "mappedimage"]` (do NOT use exact-case `ini_reader.blocks_of_type(blocks, "MappedImage")` alone — lowercase `mappedimage` and uppercase `MAPPEDIMAGE` headers must also be included, matching SAGE case-insensitive keywords and reference parser). Catch `ini_reader.IniParseError` → `raise MappedImageError(f"INI parse error: {exc}") from exc`. Wrap entire body with `except MappedImageError: raise` then explicit catches `(ini_reader.IniParseError, ValueError, TypeError, KeyError, IndexError)` → `MappedImageError` so nothing leaks non-`MappedImageError` exceptions (also guard `ini_text` is `str` and `texture_dir` is `str` at top → else `MappedImageError`).
- Validate `texture_dir`: if `texture_dir` truthy (non-empty string): must end with `"/"`, contain no `"\\"` and no `".."`, else `MappedImageError`. If empty `""`, exported path is just `f"{stem}.png"`.
- **Field helper `_field` (ambiguous multi-case-spelling duplicates rejected — never silently pick stale value):** `ini_reader` stores `blk.fields` as `Dict[str, List[str]]` grouped by exact-case key string, so mixed-case interleaved repeats (`TextureWidth`, `texturewidth`, `TextureWidth`) lose cross-key line order. Rule (identical in production `_field` and reference `_field_ref`):
  ```python
  def _field(blk: ini_reader.IniBlock, name: str) -> Optional[str]:
      target = name.lower()
      matching = [k for k in blk.fields if k.lower() == target]
      if len(matching) > 1:
          raise MappedImageError(f"ambiguous case-variant duplicate field {name!r}: {matching}")
      if not matching:
          return None
      vals = blk.fields[matching[0]]
      return vals[-1] if vals else None
  ```
  (Same exact spelling repeated twice like `Status` twice → single matching key → `vals[-1]` last value ✓. Two different case spellings like `TextureWidth` + `texturewidth` → `MappedImageError` ✓.)
  `unquote(s)` helper: `s = s.strip()`; if `len(s) >= 2 and s[0] == '"' and s[-1] == '"'` return `s[1:-1]`; else return `s`.
- Per `MappedImage` block in `mi_blocks` order:
  - `name = blk.name` (`ini_reader` already strips and unquotes block names like `"Icon Quad"` → `Icon Quad`); if not `name` → `MappedImageError`. If `name` already in `seen_names` set → `MappedImageError` (case-sensitive unique names, matching reference). Add to `seen_names`.
  - `Texture` required (`tex_raw = _field(blk, "Texture")`; `None` or `not unquote(tex_raw)` → error). `tex_src = unquote(tex_raw).replace("\\", "/")`; `base = tex_src.split("/")[-1]`.
  - `base.lower().endswith(".tga") and len(base) > 4` required; `stem = base[:-4].lower()`; `STEM_RE.fullmatch(stem)` required AND **`stem` must NOT be a Windows reserved device stem** (`stem not in RESERVED_STEMS` where `RESERVED_STEMS = {"con", "prn", "aux", "nul"} | {f"com{i}" for i in range(1, 10)} | {f"lpt{i}" for i in range(1, 10)}` — blocks `con.png`/`lpt1.png` etc. per Rule 31 canonical path safety). Else `MappedImageError`.
  - `TextureWidth` / `TextureHeight`: `_field` raw strings required (`None` → error); strip then require `re.fullmatch(r"[+-]?[0-9]+", s)` (**ASCII `[0-9]` only — no `\d` Unicode digits!**) and `len(s.lstrip("+-")) <= 10` (length cap), else `MappedImageError`. `tw = int(tw_s)`, `th = int(th_s)`; require `tw > 0 and th > 0`.
  - `Coords` required (`_field` non-`None`); `m = COORDS_RE.fullmatch(coords_raw)` else `MappedImageError` (ASCII `[0-9]` `COORDS_RE` above). Unpack `left, top, right, bottom = (int(g) for g in m.groups())`; require `left >= 0 and top >= 0 and left < right <= tw and top < bottom <= th` else `MappedImageError`.
  - If `available_textures is not None`: key `png_base = f"{stem}.png"` must be in `available_textures`. `dims = available_textures[png_base]`; require **`isinstance(dims, (list, tuple)) and len(dims) == 2 and type(dims[0]) is int and type(dims[1]) is int and dims[0] == tw and dims[1] == th`** (strict `type(d) is int` rejects `bool`, `float` like `32.0`/`32.9`, and `str` — never use `int()` coercion that silently truncates floats!). Else `MappedImageError`.
  - `status`: `status_raw = _field(blk, "Status")`; `status = unquote(status_raw) if status_raw is not None else "NONE"`; then `status = status or "NONE"`. (`ini_reader` strips `;` comments outside quotes and preserves `;` inside quotes — so `Status = "A;B"` correctly yields `"A;B"` matching reference built on `ini_reader`!)
  - Append dict with **these exact 12 keys**:
    `{"name": name, "texture": f"{texture_dir}{stem}.png", "texture_source": tex_src, "texture_width": tw, "texture_height": th, "left": left, "top": top, "right": right, "bottom": bottom, "width": right - left, "height": bottom - top, "status": status}`
- Return `out` **sorted by `"name"`** ascending (`out.sort(key=lambda e: e["name"])` — deterministic code-point order).

### `mapped_images_to_data_json` rules:
- **Validate structure before serializing (no fake-success arrays of keys/chars, strict RFC 8259 JSON, typed errors only):**
  - Require `isinstance(entries, (list, tuple))` (reject `dict`, `str`, `bytes`, `set`, `None`, generators — else `MappedImageError`!).
  - Require every element `e` satisfies `isinstance(e, Mapping)` (`from collections.abc import Mapping` — import at top of module) AND `all(isinstance(k, str) for k in e)` (all mapping keys strings — else `MappedImageError`).
  - Serialize:
    ```python
    try:
        return json.dumps([dict(e) for e in entries], sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode("utf-8")
    except (TypeError, ValueError, RecursionError) as exc:
        raise MappedImageError(f"unserializable entries: {exc}") from exc
    ```
    (`allow_nan=False` rejects `float("nan")`/`inf` with `ValueError` → wrapped into `MappedImageError` so bare `NaN`/`Infinity` tokens never appear in `.data` JSON; `RecursionError` also caught so 1500-deep nested lists inside a dict value wrap cleanly instead of leaking raw `RecursionError`.)
  - On valid entries from `parse_mapped_images` output matches `data_json_ref` + `expected_data_utf8` byte-for-byte (canonical compact UTF-8 JSON, `sort_keys=True`, no trailing newline).

## Required tests in `test_image_codecs_and_mapped_images.py` (0 skips, no Pillow/ImageMagick!)
1. **TGA golden oracle positive** (`tga_cases`, assert `len == 11` and `oracle["counts"]["tga_cases"] == 11`): `decode_tga_bytes` dims match and `bytes(img.pixels) == bytes.fromhex(expected_rgba_hex)`; `encode_png_rgba(img)` SHA-256 == `expected_png_sha256`; `tga_bytes_to_png_bytes` SHA-256 == `expected_png_sha256`; `decode_png_rgba(png_bytes)` pixels == `expected_rgba_hex` (full roundtrip!). For non-right-origin cases (`not (raw[17] & 0x10)`) also cross-check `tga_writer.load_tga(temp_file)` pixels == `expected_rgba_hex`.
2. **TGA negative oracle** (`tga_negative`, count == 18): every case raises `TgaDecodeError` (`self.assertRaises(TgaDecodeError)` — a raw `IndexError` or plain `ValueError` fails test!). Also `decode_tga_bytes("not bytes")` and `decode_tga_bytes(None)` (type: ignore) raise `TgaDecodeError`.
3. **TGA mutational fuzz** (`random.Random(1234)`, 500 mutations on valid 32bpp uncompressed & RLE TGA bytes — flip bytes, truncate at random offsets, splice RLE headers, overwrite header dims — all ≤ 2 KB buffers): every call either returns `ImageRGBA` (if it returns, verify `len(img.pixels) == img.width*img.height*4` and reasonable dims `<= MAX_IMAGE_DIM` and `img.width*img.height <= MAX_IMAGE_PIXELS`) or raises `TgaDecodeError` — **any other exception type fails the test**. Also test 500 RLE-targeted mutations biased to header/packet bytes (first 40 bytes) to stress RLE overrun/truncation paths!
4. **PNG golden oracle positive** (`png_cases`, count == **3** — 2 filter cases + 1 valid `PLTE` suggested-palette positive case which must decode pixel-exactly!) and **negative** (`png_negative`, count == **25** → all raise `PngDecodeError`, never `zlib.error`/`struct.error`/plain `ValueError` — covers `tRNS` rejection on color type 2 (plus add explicit test for `tRNS` on color type 6 RGBA too — already in `test_png_trns_rejected_rgb_and_rgba`) and 5 new `PLTE` negatives: zero length, length 1, 771-byte length, after `IDAT`, duplicate `PLTE`). Keep matching `independent_decode_png` (orchestrator already updated it with identical `PLTE` + `tRNS` rules — verify via parity test over all 3 `png_cases` and both `tRNS` color types). Wrong-type inputs `decode_png_rgba("x")` raise `PngDecodeError`. Keep RLE pre-allocation `tracemalloc` regression test (`peak < 1 MB` with `try/finally` ensuring `tracemalloc.stop()`!).
5. **PNG mutational fuzz** (`random.Random(5678)`, 500 byte flips/truncations/CRC corruptions on valid `tga_bytes_to_png_bytes` output): either valid `ImageRGBA` with consistent dimensions/pixel buffer length or `PngDecodeError` only — never `zlib.error`/`struct.error`/hang. Also explicit all-5-filter roundtrip test: craft PNGs with filter types 0,1,2,3,4 in test (or reuse oracle cases + assert all 5 filter types are exercised by decoding an independent hand-filtered row check — simplest: test `_` internal not allowed; craft small filtered PNG using local 15-line helper in test and assert `decode_png_rgba` output equals known pixels).
6. **MappedImage oracle positive & negative**: all `mi_positive` (`count == 6`) produce `mapped_images_to_data_json(parse_mapped_images(...))` whose `.decode("utf-8")` == `case["expected_data_utf8"]` exactly AND `json.loads` yields `expected_count` entries sorted by `name`; repeated calls byte-identical (determinism). All `mi_negative` (`count == 27` — 25 prior + 2 new `Coords` >10-digit cases!) raise `MappedImageError` specifically (`assertRaises(MappedImageError)` — raw `ValueError` or `IniParseError` fails!). Add explicit discriminating test for `Coords` digit-length pre-check: `Left:` + `'0'*99999` (`99,999` zeros — `int('000...')` would evaluate to `0` and PASS `Left:0` bounds if length cap were missing!) MUST raise `MappedImageError` (proves regex digit cap runs before `int()` without needing `sys.set_int_max_str_digits`!). Also test `mapped_images_to_data_json` raises `MappedImageError` for: `{}`, `{"a": 1}`, `"abc"`, `b"abc"`, `["x"]` (list of non-Mapping strings), `[{"a": {1, 2}}]`, `None`, `[{"a": float("nan")}]`, `[{"a": float("inf")}]`, `[{"a": float("-inf")}]`, `[{1: "non-string key"}]`, and a deeply nested value `e = []; c = e; for _ in range(1500): n = []; c.append(n); c = n` passed inside `[{"a": e}]` (assert `MappedImageError`, never raw `TypeError`/`ValueError`/`RecursionError`). Also assert valid `tuple` of dicts `({"b": 2, "a": 1},)` IS accepted producing canonical sorted bytes! Also keep non-str `ini_text` `MappedImageError` and the 500-mutation production-vs-reference differential parity test.
7. **End-to-end closed-loop sprite atlas test (no Pillow/ImageMagick)**:
   - Build ≥ 5 non-uniform sprites (`tga_writer.ImageRGBA.new` + set_pixel pattern formula per x,y) with sizes like `(16, 24), (32, 32), (7, 11), (64, 40), (20, 20)` and names `SpriteA`..`SpriteE`.
   - `atlas, entries = tga_writer.pack_atlas(sprites_list, size=128, padding=2, texture_name="ui_atlas.tga")` — save `atlas` to TGA bytes in `tempfile` (`atlas.save_tga(p, bits=32, flip_v=True)` then `p.read_bytes()`), convert with `tga_bytes_to_png_bytes(tga_bytes)` → PNG bytes, decode with `decode_png_rgba` → `dec_atlas`.
   - Format `ini_text = tga_writer.format_mapped_images_ini(entries)` and run `parsed = parse_mapped_images(ini_text, available_textures={"ui_atlas.png": (dec_atlas.width, dec_atlas.height)})`; assert count matches `len(entries)` and names match.
   - For each sprite: find its entry in `entries` by name (`left, top, width, height`), crop from `dec_atlas` (`dec_atlas.crop(left, top, width, height)`) and assert `bytes(cropped.pixels) == bytes(original_sprite.pixels)` **pixel-exact** — proves TGA orientation, BGRA channels, PNG encoding/decoding, and MappedImage `Coords` all agree! Also run twice and assert identical `.data` bytes.
