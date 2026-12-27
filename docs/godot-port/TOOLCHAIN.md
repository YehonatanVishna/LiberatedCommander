# LiberatedCommander Godot Port — Toolchain & Machine Profile (Phase 0)

Recorded on the Windows development workstation during Phase 0 setup.

## 1. Toolchain versions (pinned)

| Component | Version / identifier | Location / configuration |
|---|---|---|
| Rust toolchain | **Rust 1.101.0** (`4fe83d837 2026-12-22`), `x86_64-pc-windows-msvc` | `C:\Users\Administrator\.cargo\bin` (rustup-managed). Pinned in `rust-toolchain.toml` (`channel = "1.101.0"`, `profile = "default"`, components `rustfmt`, `clippy`). `Cargo.lock` committed. |
| `cargo` | 1.101.0 (`6b5fa4792 2026-12-16`) | Same `.cargo\bin` directory (not on default PATH; scripts prepend `$env:USERPROFILE\.cargo\bin`). |
| `rustc` LLVM | LLVM 23.1.8 | Bundled with rustc 1.101.0. |
| `clippy` | 0.1.101 (`4fe83d837d`) | Used with `-- -D warnings` in machine gates. |
| `rustfmt` | 1.12.0-stable (`4fe83d837d`) | Used with `cargo fmt --all -- --check`. |
| Godot Editor / runtime | **Godot 4.7.2-stable** official build `ed1daf0bf` (`4.7.2.stable.official.ed1daf0bf`), 64-bit Windows | Portable install at `C:\Users\Administrator\AppData\Local\Programs\Godot\4.7.2-stable\Godot_v4.7.2-stable_win64.exe` (outside repo). Override with `GODOT_EXE` env var or `--godot` CLI flag. |
| `godot` Rust crate (`gdext`) | **`=0.5.6`** (exact pinned version in `Cargo.toml`), feature `api-4-7` | Runtime minor matches editor (`4.7`). API compatibility rule: extension built against `api-4-7` requires Godot runtime `>= 4.7`. |
| MSVC linker | Visual Studio **18 Community**, MSVC `14.44.35207` / `14.50.35717` (`link.exe` Hostx64/x64) | `C:\Program Files\Microsoft Visual Studio\18\Community\VC\Tools\MSVC\...` — found automatically by rustc's MSVC linker detection. |
| Python | **3.12.10** via `py -3` launcher (`C:\Users\Administrator\AppData\Local\Programs\Python\Python312\python.exe`) | Note: `python` / `python3` on PATH resolve to WindowsApps shims — **always use `py -3` on this machine** (or `sys.executable` from scripts). |
| Pillow | **13.0.0** already installed for `py -3` | Used by `gen_textures.py` and icon preparation. |
| ImageMagick | Not installed on this Windows machine | Legacy `test_tga_24_32_zhca_bmp_ico_png_atlas` skips its ImageMagick round-trip subcheck (pre-existing skip in legacy suite; Godot export tests use pure-Python `tga_writer` PNG output and must have 0 skips). |

## 2. Godot export templates status

Export templates (`.tpz` for Windows Desktop and Linux) are **not yet installed** — they are only required for standalone `.exe`/ELF `.pck` export gates in **Phase 1 exit gate** and **Phase 6**.

When Phase 1 begins, download the official `Godot_v4.7.2-stable_export_templates.tpz` from `https://github.com/godotengine/godot/releases/tag/4.7.2-stable` (also download Godot's `SHA256-SUMS.txt` or verify against the release page checksum) and extract to Godot's expected per-user directory (Windows: `%APPDATA%\Godot\export_templates\4.7.2.stable\` containing `windows_release_x86_64.exe`, `linux_release.x86_64`, etc. — verify exact filenames via `godot --headless --export-release` dry-run output once `export_presets.cfg` exists).

## 3. Hardware profile and concurrency budget

- **CPU:** 11th Gen Intel Core i7-1165G7 @ 2.80 GHz — **4 physical cores / 8 logical processors** (mobile/ultrabook-class CPU).
- **RAM:** **15.7 GB** total physical memory.
- **Disk:** **90.2 GB free** on `C:` at Phase 0 start.
- **Safe concurrency budget derived from hardware:**
  - Default: **1 writer lane** in main checkout; 2 read-only reviewers per increment (reviewers do not compile).
  - Maximum parallel writer lanes (opt-in only after Phase 1 canary approval): **2 lanes** in separate worktrees, each restricted to **`cargo build/test -j2`** so combined compilation jobs never exceed 4 concurrent codegen processes and RAM stays comfortably under 15.7 GB.
  - Require **>30 GB free disk** before creating any additional worktree or `CARGO_TARGET_DIR`. Each worktree uses its own `CARGO_TARGET_DIR` under `build/target-lane<N>/` (never shared with another running build).
  - Never run Cargo builds inside subagent processes: only orchestrator runs builds, serialized per target directory. Do not edit `.rs` files in a target directory while a background `cargo` process is compiling it.

## 4. Baseline legacy state recorded before pre-step commit

- Commit `main` before pre-step: `3d4449099` (`Add localized SIDE:* keys for LAN faction dropdowns`).
- 54 pre-existing logical file changes (rebrand from `OpenCommandVanguard` to `LiberatedCommander`) committed to local `main` as commit `7258b42d9` (not pushed).
- Baseline test run before pre-step: `py -3 -m unittest discover -s tools/asset_gen/tests -v` → **Ran 30 tests in 0.443s — OK (skipped=1)** (`test_tga_24_32_zhca_bmp_ico_png_atlas` skipped for missing ImageMagick). `LICENSE.md` diff empty.
- `feature/gddot-rewrite` fast-forwarded to `7258b42d9` and plan committed (`ef1036ba0`).

## 5. Verified GDExtension & Godot CLI integration notes (Phase 0 bring-up)

- **gdext 0.5.6 API details used in `lc-gdext`:**
  - `SimRoot` extends `Node3D` (`#[class(base=Node3D)]`), default entry symbol `gdext_rust_init` matches `.gdextension` (no custom entry symbol configured).
  - `Base<Node3D>` field `self.base` does not expose `get_node_or_null` directly — import `godot::obj::WithBaseField` and call `self.base().try_get_node_as::<Label3D>("../StatusLabel")` (returns `Option<Gd<Label3D>>`, never panics on missing node).
  - `INode3D::process(&mut self, delta: f32)` receives render delta as `f32` — convert to seconds accumulator **outside** `lc-sim` (`lc-sim` stays float-free); cap catch-up steps per frame at 8 to avoid spiral of death after debugger pauses.
  - Custom Rust methods (`get_tick`, `get_state_hash_hex`, `set_paused`) exposed with `#[func]`; in GDScript `SceneTree` E2E scripts store the node in an **untyped (`Variant`)** variable (`var _sim = null`) and verify `has_method(...)` before calling so GDScript's static analyzer never rejects extension-only methods on a hard-typed `Node` base.
- **Godot headless CLI rules verified empirically on 4.7.2:**
  - **Never combine `--import` with `--quit`** (`0xC0000005` crash during layout load). Run `godot --headless --path godot --import` alone — it imports, writes `.godot/extension_list.cfg`, and exits `0`.
  - `.godot/extension_list.cfg` (produced by import) is required for Godot runtime to load `.gdextension` files. Always run `--import` once after copying a fresh `godot/bin/` library on a clean checkout before running scenes or `--script` E2E scripts.
  - Headless E2E runner (`Tests/godot_e2e/phase0_sim_root_e2e.gd`, `extends SceneTree`): `_process` may run once after `_initialize()` calls `quit(1)`, so guard `_process` on `_failed` and null node references before touching nodes.
  - On this Windows host, paths created as `tests/...` resolve into the existing tracked `Tests/` directory (case-insensitive NTFS). Use canonical `Tests/godot_e2e/` everywhere (scripts, workflow `paths`, spec cards) so Linux CI finds the exact case.
