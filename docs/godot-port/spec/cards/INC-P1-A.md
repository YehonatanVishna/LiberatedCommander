# Spec Card `INC-P1-A` — Standalone W3D Reader & Deterministic glTF 2.0 GLB Exporter

## Scope & allowed files (STRICT — touch no other files)
1. `tools/asset_gen/export_godot/w3d_reader.py` (new — pure-stdlib W3D v4.2 / HTree v4.1 / HLod v1.0 / HAnim v4.1 reader).
2. `tools/asset_gen/export_godot/glb_writer.py` (new — pure-stdlib glTF 2.0 binary `.glb` writer, structural validator, and batch exporter).
3. `tools/asset_gen/tests/godot_port/test_w3d_and_glb_exporter.py` (new — self-contained unit + full-roster 94-model / 44-clip + determinism + watchdog DoS tests).
4. `scripts/ci_phase0.py` (add `"tools.asset_gen.tests.godot_port.test_w3d_and_glb_exporter"` to `GODOT_PORT_TEST_MODULES`).

## NEVER-EDIT
- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `tools/asset_gen/formats/w3d_writer.py`, `tools/asset_gen/models/gen_models.py`.

## Dependency, hygiene & security rules
- Pure Python stdlib only (`struct`, `json`, `math`, `hashlib`, `dataclasses`, `pathlib`, `typing`). **NO Pillow, NO external glTF library, NO subprocess in production code.**
- SPDX header `# SPDX-License-Identifier: GPL-3.0-or-later` and pure LF (`\n`) line endings on all new Python files.
- **Zero skipped tests** in `tools/asset_gen/tests/godot_port/`. All tests generate fixtures into `tempfile.TemporaryDirectory()` (never rely on pre-existing `build/`).
- No raw internal exception leaks: `w3d_reader` raises only `W3dReadError(ValueError)`; `glb_writer` raises only `GlbWriteError(ValueError)`.

## Clean-room engine citations
- `Core/Libraries/Source/WWVegas/WW3D2/w3d_file.h` (chunk IDs, container flag `0x80000000`, struct layouts matching `tools/asset_gen/formats/w3d_writer.py`).
- `Core/Libraries/Source/WWVegas/WW3D2/meshmdlio.cpp:1221` (`read_stage_texcoords`: `V = 1.0 - V` flip).
- `Core/Libraries/Source/WWVegas/WW3D2/htree.cpp:325` (`Matrix3D::Multiply(pivot->BaseTransform, anim_tm, &curr_tm)` composition order).

## 1. `w3d_reader.py` contract
- Hard bounds caps checked **before** allocations (Rule 36):
  - `MAX_W3D_BYTES = 64 * 1024 * 1024`
  - `MAX_VERTICES = 200_000`
  - `MAX_TRIANGLES = 400_000`
  - `MAX_PIVOTS = 512`
  - `MAX_ANIM_FRAMES = 4096`
  - `MAX_ANIM_CHANNELS = 4096`
  - `MAX_CHUNK_DEPTH = 16`
- Chunk framing guarantees strict cursor progress (`pos` advances `>= 8` bytes per chunk; rejects trailing partial headers and child chunks extending past parent bounds).
- Rejects non-bytes input, empty input, zero recognized top-level chunks, duplicate `HIERARCHY`, duplicate `HLOD`, non-finite floats (`NaN`/`Inf`), out-of-bounds triangle vertex indices, invalid pivot parent indices (`pivot[0].parent_idx != 0xFFFFFFFF` or `pivot[i].parent_idx >= i`), mismatched sub-object references (when `HIERARCHY` is present), and invalid animation frame ranges / vector lengths / channel types.
- Parses: `HIERARCHY` (v4.1 header 36B, pivots 60B each), `MESH` (v4.2 header3 116B, vertices, normals, optional influences/DCG/texcoords/texture_name/user_text, triangles 32B each, vertex_materials, shaders 16B), `HLOD` (v1.0 header 40B, LOD0 sub-objects 36B each), `ANIMATION` (v4.1 header 44B, `ANIMATION_CHANNEL` types `0..=6`, `BIT_CHANNEL` type `0` LSB-first).
- Returns frozen dataclasses: `W3dPivot`, `W3dShader` (with `.shader_kind`), `W3dVertexMaterial`, `W3dMesh`, `W3dHierarchy`, `W3dHlodSubObject`, `W3dHlod`, `W3dAnimChannel`, `W3dBitChannel`, `W3dAnimation`, `W3dFile`.

## 2. `glb_writer.py` contract
- Right-handed det=+1 basis change (`-90°` about `+X`, preserves triangle winding):
  - `w3d_vec3_to_gltf(x, y, z) = (x, z, -y)` with float32 roundtrip and `-0.0 -> 0.0` canonicalization.
  - `w3d_normal_to_gltf(nx, ny, nz)` applies basis change and re-normalizes (fallback `(0.0, 1.0, 0.0)`).
  - `w3d_quat_to_gltf(qx, qy, qz, qw) = (qx, qz, -qy, qw)` normalized (fallback `(0.0, 0.0, 0.0, 1.0)`).
  - `w3d_uv_to_gltf(u, v) = (u, 1.0 - v)` (`meshmdlio.cpp:1221` parity).
- Animation composition (`htree.cpp:325`):
  - `t_local_w3d = base_t + rotate_vec(base_q, (dx, dy, dz))` (delta defaults to `0.0` outside `[first_frame, last_frame]`).
  - `q_local_w3d = quat_mul(base_q, anim_q)` (identity outside `[first_frame, last_frame]`; supports `Q` and Euler `XR`/`YR`/`ZR` via `Rz * Ry * Rx`), hemisphere continuity enforced across adjacent frames.
  - `BIT_CHANNEL_VIS` (`channel_type == 0`) exported as `STEP` `scale` track (`[1, 1, 1]` visible / `[0, 0, 0]` hidden, using `default_val` outside `[first_frame, last_frame]`).
- Materials: deduplicated deterministically; `HOUSECOLOR` submeshes preserve `HOUSECOLOR_*` material naming and `extras.lc_housecolor = True`; `extras` carries `lc_cast_shadow`, `lc_hidden`, `lc_housecolor`, `lc_mesh_name`, `lc_shader_kind`, `lc_texture` (`*.png` lowercased or `None`). Self-contained GLB (no broken external image URIs).
- Binary packing (Rule 25):
  - JSON serialized with `sort_keys=True, separators=(",", ":"), allow_nan=False`.
  - All bufferViews and chunks 4-byte aligned; JSON chunk padded with `0x20`, BIN chunk padded with `0x00`; `buffers[0].byteLength == len(bin_padded)`.
  - `POSITION` accessor `min`/`max` computed **after** coordinate conversion from exact float32 values written to BIN.
  - `bufferView.target` set to `34962` (`ARRAY_BUFFER`) for vertex attributes, `34963` (`ELEMENT_ARRAY_BUFFER`) for indices, and omitted on animation keyframe bufferViews.
  - `UNSIGNED_SHORT` (`5123`) indices when `n_verts <= 65535`, else `UNSIGNED_INT` (`5125`).
- Exports `w3d_to_glb_bytes`, `parse_glb_bytes` (structural validator), and `export_w3d_models_to_glb` (94 models + 44 infantry animation clips `Idle`/`Walk`/`Fire`/`Die`, deterministic manifest).
