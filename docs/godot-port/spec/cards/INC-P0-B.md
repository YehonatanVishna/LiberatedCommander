# Spec Card `INC-P0-B` — `lc-net` Codec, `lc-data` Manifest, `lc-gdext` Bridge & Godot Project (Post-Round-1 Contract)

## Scope & allowed files
- `crates/lc-net/**`, `crates/lc-data/**`, `crates/lc-gdext/**`.
- Workspace manifests (`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`).
- Godot files (`godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/scenes/Main.tscn`, `godot/icon.png`, `godot/icon.png.import`, `godot/LiberatedCommander.gdextension.uid`).

## Locked rules & invariants
- **`lc-net` untrusted input:** `MAX_DATAGRAM_BYTES = 1100`, `MAX_COMMANDS_PER_BATCH = 256`, `MAX_SINGLE_COMMAND_BYTES = 768`. `decode` rejects oversized datagrams, `< 12` bytes, non-1 version byte, count > 256 BEFORE allocation, truncated lengths/payloads, and trailing bytes without panicking. `encode` enforces same caps & total ≤ 1100 bytes.
- **`canonical_sort_commands` total order:** sorts by full tuple `(slot, seq, payload_bytes)` (`a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2))`) so two peers given reversed inputs with tied `(slot, seq)` produce **identical** sorted order — never arrival-order dependent. Tested with reversed inputs.
- **`sanitize_map_id`:** non-empty length ≤ 64 bytes, all ASCII alphanumeric or `_` or `-` (blocks `.`, `..`, `/`, `\`, spaces, unicode).
- **`lc-data` strict canonical lowercase ASCII path grammar (`is_valid_data_path`):**
  - Must be ASCII, non-empty, no leading `/` or `\`, no `\`, `:`, NUL, control chars, wildcards, spaces, or uppercase.
  - `/`-separated non-empty segments; every directory segment must be a valid stem; last segment = valid stem + lowercase `.data` or `.json` (stem contains no `.`).
  - Valid stem: non-empty; starts with `[a-z0-9_]`; all chars `[a-z0-9_-]`; not a Windows reserved device stem (`con`, `prn`, `aux`, `nul`, `com1..9`, `lpt1..9` — `com10` allowed).
  - This inherently blocks trailing space/dot segments (`".. "`), case collisions (`Foo.data`), hidden segments (`.hidden`), traversal (`..`), Unicode NFC/NFD issues, and invalid filenames.
  - `validate_manifest`: `schema_version == 1`, non-empty files, `windows(2)` strictly `pair[0].path < pair[1].path` (strictly ascending = unique + sorted).
- **`lc-gdext` boundary:**
  - `SimRoot` (`Node3D` GDExtension class, entry symbol `gdext_rust_init` matching `.gdextension`) advances `World` only via fixed 30 Hz accumulator in `process` (`TICK_SECONDS = 1.0/30.0`, max 8 steps/frame, render `f32` delta stays outside `lc-sim`).
  - `ready()` has `initialized_once` guard so the 30-tick initial warm-up runs **only once** even if Godot `request_ready()` re-fires; status label update via panic-free `self.base().try_get_node_as::<Label3D>("../StatusLabel")` (using `WithBaseField` `.base()` method).
  - Release profile must NOT set `panic = "abort"`.
- **Godot config:** trademark-free LiberatedCommander name/description, custom user dir `"LiberatedCommander Data"`, 1280×720 `canvas_items`/`expand` stretch, no default boot logo, `api-4-7` / `compatibility_minimum = "4.7"`, zero forbidden trademark strings.
