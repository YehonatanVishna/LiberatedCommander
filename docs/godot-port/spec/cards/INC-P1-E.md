# Spec Card `INC-P1-E` — Rust `lc-data` Schemas & Phase 1 Exit Gate

## Scope & allowed files (STRICT — touch no other files)
1. `Cargo.toml`, `Cargo.lock` (add `lc-data` to `[workspace.dependencies]` and `lc-gdext` dependencies; add `serde_json` to `lc-gdext` dependencies if needed), `.gitattributes` (add LF enforcement for `godot/shaders/**`).
2. `crates/lc-data/Cargo.toml`, `crates/lc-data/src/lib.rs`, and new `crates/lc-data/src/{ids,tables,media,maps,database,validate}.rs` (typed `serde` schemas, `GameDatabase`, cross-reference validator; pure Rust, no `std::fs`, no `HashMap`/`HashSet`).
3. `crates/lc-data/tests/fixtures/data/**` (committed canonical snapshot of the 28 exported `.data` files: 19 root files + 9 `maps/<id>.data`).
4. `crates/lc-data/tests/p1e_database_golden.rs` (integration tests loading all 28 fixture files via `include_bytes!`, semantics lookup, and negative mutations).
5. `crates/lc-gdext/Cargo.toml`, `crates/lc-gdext/src/lib.rs`, and new `crates/lc-gdext/src/data_catalog.rs` (`DataCatalog` Godot class loading every `.data` through Godot `FileAccess` and calling `lc-data`).
6. `godot/shaders/team_color.gdshader` and its Godot-generated companion `godot/shaders/team_color.gdshader.uid` (team-color instance shader used by the gate).
7. `Tests/godot_e2e/phase1_exit_gate.gd` (headless Godot Phase 1 exit-gate scene script).
8. `scripts/run_godot_phase1_gate.py` (cross-platform driver: builds self-contained synthetic export fixture, generates temp Godot project, imports, exports `.pck`, runs gate from `.pck`).
9. `tools/asset_gen/godot_port/phase1_fixture.py` (pure-stdlib self-contained synthetic export fixture builder used by the driver; no Pillow/PIL/gen_textures, no subprocess in production code).
10. `scripts/ci_phase0.py` (register new test module and run the Phase 1 exit gate after `lc-gdext` is built).
11. `tools/asset_gen/tests/godot_port/test_phase1_gate_and_lc_data_fixture.py` (new pure-stdlib tests, 0 skips, temp dirs only; registered in `ci_phase0.py`).

## NEVER-EDIT
- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/spec/**` (except this card commit), `tools/asset_gen/roster.py`, all existing `tools/asset_gen/export_godot/*.py`, `tools/asset_gen/export_godot.py`, `tools/asset_gen/maps/gen_maps.py`, `tools/asset_gen/ini/**`, `tools/asset_gen/models/gen_models.py`, `tools/asset_gen/audio/**`, `tools/asset_gen/ui/**`, `tools/asset_gen/formats/**`, `tools/asset_gen/godot_port/{command_overlay,power_params,upgrade_effects,spec_constants,ini_reader,map_reader}.py`, existing `tools/asset_gen/tests/godot_port/*.py`, `Tests/godot_e2e/phase0_sim_root_e2e.gd`, `scripts/run_godot_e2e.py`, `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/scenes/Main.tscn`.

## Dependency, hygiene & security rules
- **Pure Rust (`lc-data`)**: `#![forbid(unsafe_code)]`, `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`; no `std::fs`, no `HashMap`/`HashSet` (use `BTreeMap`/`BTreeSet`/`Vec`), no wall-clock time, no threads. `lc-gdext` keeps no `std::fs`/`fs::` (all reads via Godot `FileAccess`).
- **Pure Python stdlib** in `phase1_fixture.py`, `run_godot_phase1_gate.py`, `test_phase1_gate_and_lc_data_fixture.py` (no Pillow/PIL, no `gen_textures`, no third-party imports). SPDX header `# SPDX-License-Identifier: GPL-3.0-or-later` and pure LF on all new files.
- **Typed errors**: `lc-data` exposes `DataError` (implements `Display + Error`) and never panics on malformed input. `run_godot_phase1_gate.py` catches `OSError/ValueError/KeyError/IndexError/TypeError/OverflowError/RecursionError` into a single `Phase1GateError(ValueError)` and returns exit code 1 with a concise stderr message (no raw traceback).
- **Bounded reads**: `lc-data` enforces `MAX_DATA_FILE_BYTES = 64 * 1024 * 1024` on every byte slice before JSON parsing (`DataError::FileTooLarge`). `DataCatalog` checks `FileAccess::get_length()` against `lc_data::MAX_DATA_FILE_BYTES` before `get_buffer`.
- **Trademark/legal**: fixture `.data` files are generated outputs containing zero forbidden trademarks; the legacy key `GUI:Command&ConquerGenerals` must be absent in `strings_en.data`. No user-facing strings added to game UI (`godot/project.godot` untouched).

## 1. `lc-data` public API (exact names)

Keep the existing manifest API (`DATA_SCHEMA_VERSION`, `DataFileEntry`, `DataManifest`, `ManifestError`, `parse_manifest`, `validate_manifest`, `is_valid_data_path`) intact. Add:

```rust
pub const ROOT_DATA_FILES: [&str; 19] = [ // sorted ascending, canonical relative paths
    "ai_profiles.data", "armor.data", "audio_events.data", "commands.data",
    "cursors.data", "factions.data", "fx.data", "gamedata.data",
    "input_defaults.data", "locomotors.data", "mapped_images.data",
    "maps_manifest.data", "objects.data", "ocl.data", "powers.data",
    "sciences.data", "strings_en.data", "upgrades.data", "weapons.data",
];
pub const EXPECTED_MAP_IDS: [&str; 9] = [
    "campaign_china", "campaign_gla", "campaign_usa", "dustbowl_valley",
    "emerald_crossing", "frostline_ridge", "iron_metropolis",
    "shellmapliberatedcommander", "six_peaks_basin",
];
pub const MAX_DATA_FILE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataError {
    MissingFile(String),
    UnexpectedFile(String),
    FileTooLarge { file: String, size: usize },
    ReadFailed { file: String, message: String },
    InvalidJson { file: String, message: String },
    Validation(Vec<String>),
}

/// Loads exactly the 28 canonical files: 19 `ROOT_DATA_FILES` + 9 `maps/<id>.data`.
/// Rejects missing/extra paths and files over `MAX_DATA_FILE_BYTES`.
pub fn sha256_hex(bytes: &[u8]) -> String;
pub fn load_database_from_bytes(files: &BTreeMap<String, Vec<u8>>) -> Result<GameDatabase, DataError>;

/// Deterministic read order: `ROOT_DATA_FILES` sorted, then `maps/<id>.data` sorted.
/// `read(relative_path)` returns raw bytes or an error message; callback paths are
/// `"<root file>"` / `"maps/<id>.data"`. A callback `Err(msg)` maps to `ReadFailed`.
pub fn load_database_with<F>(mut read: F) -> Result<GameDatabase, DataError>
where
    F: FnMut(&str) -> Result<Vec<u8>, String>;

/// Full semantic + cross-reference validation. Returns all collected errors in
/// `DataError::Validation(Vec<String>)` (deterministic order) if non-empty.
pub fn validate_database(db: &GameDatabase) -> Result<(), DataError>;
```

Typed ID newtypes (transparent `String` wrappers deriving `Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize`, with `new(impl Into<String>)`, `as_str()`, `From<&str>`, `From<String>`, `Display`):
`TemplateId`, `WeaponId`, `ArmorId`, `LocomotorId`, `UpgradeId`, `ScienceId`, `PowerId`, `OclId`, `FxListId`, `CommandSetId`, `CommandButtonId`, `StringKey`, `StringKeyLike` (for any string key not necessarily in strings table), `MapId`, `AudioEventId`, `MappedImageId`, `DamageTypeId`.

Typed enums:
- `CommandName` (serde `SCREAMING_SNAKE_CASE`): `AttackMove`, `CancelUnitBuild`, `CancelUpgrade`, `CaptureBuilding`, `DeployEmpMines`, `DozerConstruct`, `DozerConstructCancel`, `Evacuate`, `ExitContainer`, `Guard`, `None`, `ObjectUpgrade`, `PlaceBeacon`, `PlayerUpgrade`, `PurchaseScience`, `Sell`, `SetRallyPoint`, `SpecialPower`, `SpecialPowerFromShortcut`, `Stop`, `UnitBuild`; method `ui_kind(&self) -> UiCommandKind` implementing the exact 1:1 mapping in `data_tables.UI_COMMAND_KIND_MAP`.
- `UiCommandKind` (serde explicit PascalCase names matching exported `ui_kind` strings, e.g. `DeployEMPMines`, `ResearchPlayerUpgrade`, `CastSpecialPowerShortcut`).
- `UpgradeEffect` adjacently tagged `#[serde(tag = "kind", content = "params", rename_all = "snake_case")]` with variants covering all 10 exported kinds (`damage_type_resist`, `auto_deposit_bonus`, `emp_mines_deploy`, `damage_taken_mult`, `radar`, `cohesion_aura`, `worker_speed_and_capacity`, `unlock_capture`, `damage_type_bonus`, `out_of_combat_regen`).
- `PowerParams` internally tagged `#[serde(tag = "handler", rename_all = "snake_case")]` covering all 10 handlers (`missile_strike`, `airstrike`, `spawn_ocl`, `area_reveal`, `repair_zone`, `orbital_beam`, `rocket_salvo`, `artillery_barrage`, `emp_pulse`, `minefield`). Each variant has exact fields and `#[serde(deny_unknown_fields)]`.
- `SciencePassiveEffect` for passive `SCIENCE_INS_BOUNTY` (`kind == "kill_cost_bounty"`, `params.bounty_fraction == "0.2"`, `rounding == "ceil"`, `skip_under_construction == true`, `point_cost == 1`, non-empty `truthful_desc`; `popup_text_key` exists in strings).

`GameDatabase` holds all typed tables with public fields:
`factions: FactionsTable`, `objects: ObjectsTable`, `weapons: WeaponsTable`, `armors: ArmorTable`, `locomotors: LocomotorsTable`, `upgrades: UpgradesTable`, `sciences: SciencesTable`, `powers: PowersTable`, `ocl: OclTable`, `fx: FxTable`, `gamedata: GameDataTable`, `ai_profiles: AiProfilesTable`, `commands: CommandsTable`, `input_defaults: InputDefaultsTable`, `strings: StringsTable`, `audio_events: AudioEventsTable`, `cursors: CursorsTable`, `mapped_images: Vec<MappedImageDef>`, `maps_manifest: MapsManifest`, `maps: BTreeMap<String, MapData>`.
Every fixed-shape struct uses `#[serde(deny_unknown_fields)]`; dynamic maps use `BTreeMap<String, T>`; unknown JSON fields fail with `InvalidJson`. Schema fields mirror the exporter's JSON 1:1 (`data_tables.py`, `map_exporter.py`, `media_exporter.py`, `ani_exporter.py`, `texture_exporter.py`) without dropping/renaming fields. `schema_version` typed `u32`.

Query/count helpers on `GameDatabase` (all infallible):
- `object(&self, id: &TemplateId) -> Option<&ObjectTemplateDef>`, `weapon(&self, id: &WeaponId) -> Option<&WeaponDef>`, `armor(&self, id: &ArmorId)`, `locomotor(&self, id: &LocomotorId)`, `upgrade(&self, id: &UpgradeId)`, `science(&self, id: &ScienceId)`, `power(&self, id: &PowerId)`, `map(&self, id: &str) -> Option<&MapData>`, `command_set(&self, id: &CommandSetId) -> Option<&Vec<CommandButtonId>>`, `command_button(&self, id: &CommandButtonId)`, `mapped_image(&self, name: &str)`, `text(&self, key: &str) -> Option<&str>`.
- `summary(&self) -> DatabaseSummary` deterministic struct with fields `data_files: usize` (28), `objects`, `weapons`, `armors`, `damage_types`, `locomotors`, `upgrades`, `sciences`, `grantable_sciences`, `powers`, `ocls`, `fx_lists`, `particle_systems`, `command_buttons`, `command_sets`, `mapped_images`, `cursors`, `strings`, `audio_events` (sound_effects count), `speech`, `eva_events`, `music_tracks`, `maps`, `campaigns`, `factions`.
- `gate_sample_models(&self) -> Option<Vec<GateSampleModel>>` returns the 6 deterministic gate models in order: `CoalitionMBT`, `CoalitionDualTank`, `SyndicateMBT`, `InsurgentTechnical`, `CoalitionAssaultTrooper`, `SyndicateShockTrooper`; fields `template: String`, `model_glb: String`, `has_turret: bool`, `turret_pivot: Option<String>`, `pitch_pivot: Option<String>`, `muzzle_names: Vec<String>`, `animated: bool` (`true` iff `model` starts with `"ui_"`). Returns `None` if any sample is missing.

## 2. `lc-data` validation contract (`validate_database`)

Must mirror the exporter's cross-reference checks (`data_tables.validate_data_tables`, `export_godot.validate_export_tree`, `map_exporter.validate_map_data/validate_maps_manifest`) plus:
- **Root set & schema:** all root tables `schema_version == 1`; `strings_en.locale == "en"`; `GUI:Command&ConquerGenerals` absent; `mapped_images.data` top-level list. Every raw JSON string key/value in all 28 files (root tables, map payloads, manifest) is scanned for embedded NUL bytes and forbidden trademark tokens with `map_exporter._FORBIDDEN_TRADEMARK_RE`-equivalent semantics (case-insensitive, `[\s_.-]` separators including Unicode whitespace, `c&c` followed by `generals`, word boundaries for `generals`/`ea games`).
- **Exact counts:** factions 3 (`America`, `China`, `GLA`), multiplayer colors 8, starting money choices 4 (unique values, exactly 1 default matching `default_starting_money`), campaigns 3, objects 92, weapons 35, armors 10, damage_types 9 unique, locomotors 7, upgrades 14, sciences 12, grantable sciences 9, powers 11, OCLs 4, fx_lists 12, particle_systems 19, command max_slots 18, mapped_images 200, cursors 48, audio sound_effects 111, speech 28, eva 53, music 10, maps 9.
- **Strings:** every referenced key exists: object `display_key` (except `DefaultThingTemplate`), upgrade `display_key`/`desc_key`, science `display_key`/`desc_key`, power `display_key`/`desc_key`, command button `text_label_key`/`desc_label_key`, faction `display_key`/`desc_key`, campaign `name_key`/mission `location_key`/`name_key`/`objective_key` + `unit_name_keys`, color `tooltip_key`, rank `rank_name_key`, passive effect `popup_text_key`, map `display_key`.
- **Objects:** `name` == map key; `DefaultThingTemplate` exists with `scale == "1"`; every `weapon_slots` value exists; `armor`/`locomotor`/`prereqs`/`command_set`/`special_power`/`death_fx`/`death_ocl` refs resolve; category in `{abstract_default, building, unit, world}`; side in `{America, China, GLA, Civilian}`; geometry shape in `{BOX, CYLINDER, SPHERE}`; canonical decimals for `build_time_sec`, `scale`, `vision_range`, `shroud_clearing_range`, `geometry.*`, `initial_health`, `max_health`, `physics_mass`, `weapon_mount` rates/offsets, `heal_aura.radius`, `production` offsets; `model_glb == Some(format!("models/{model}.glb"))` with canonical model stem for every non-`DefaultThingTemplate`; `model_glb` null only for `DefaultThingTemplate`; `auto_deposit` positive amount/period; `heal_aura` positive amount/period; `production.max_queue` in `1..=9`; `voice_*` exist in `sound_effects`; `barrel_count >= 0`; `has_turret` implies non-empty `turret_pivot` and `pitch_pivot`; muzzle names non-empty; weapon mount `muzzle_pivots[].offset_*` canonical.
- **Weapons:** `name` == key; `damage_type` in armor `damage_types`; `projectile_object` resolves; non-empty `fire_fx`/`detonation_fx` resolve in `fx_lists`; `fire_sound` exists in `sound_effects`; canonical non-negative decimals for `attack_range`, `min_range`, `damage`, `damage_radius`, `weapon_speed`; `min_range <= attack_range`; `clip_size`, `delay_ms`, `delay_ticks`, `clip_reload_ms`, `clip_reload_ticks` non-negative; `delay_ticks == ceil(delay_ms * 30 / 1000)` and `clip_reload_ticks == ceil(clip_reload_ms * 30 / 1000)`; `radius_damage_affects` subset of `{ALLIES, ENEMIES, NEUTRALS}` unique.
- **Armor/Locomotors:** armor `name` == key; raw/resolved maps have exact key set == `damage_types` with canonical non-negative multipliers; `DEFAULT` present. Locomotor `name` == key; canonical non-negative numeric fields; non-empty `surfaces`; bool `stick_to_ground`.
- **FX/OCL:** fx_lists `name` == key; particle refs resolve; sound refs resolve; view_shakes in `{NORMAL, STRONG, SUBTLE}`; damage_fx major/minor keys subset of `damage_types` with `DEFAULT` and FX refs resolve; particle `name` == key, `texture` canonical `<stem>.png`; OCL `name` == key, non-empty entries, `CreateObject` object refs resolve to objects, `CreateDebris` model refs non-empty, count > 0, optional canonical decimals.
- **Commands:** `max_slots == 18`; button `name` == key; `command.ui_kind() == ui_kind`; targets resolve; `text_label_key`/`desc_label_key` exist; `border_type` in `{ACTION, BUILD, SYSTEM, UPGRADE}`; options in `{NEED_SPECIAL_POWER_SCIENCE, NEED_TARGET_POS, OK_FOR_MULTI_SELECT, TARGET_OBJECT}` unique; `cost` when present >= 0; command sets `<= max_slots`, no duplicate buttons, all buttons exist; overrides object/set exist; every button image and upgrade `button_image`/power `cameo`/science `cameo`/faction image exists in mapped_images.
- **Upgrades/Sciences/Powers:** upgrade `name` == key, effect present, prereq resolves, purchase_sites buildings/button/command_sets resolve, button `target_upgrade == name`, button appears in each listed command set and in at least one command set, build cost/ticks >= 0, `build_ticks == ceil(build_time_sec * 30)` (integer seconds as in data; compare exact ceil from canonical decimal), image/desc/display resolve. Sciences: `name` == key, faction_side valid, prereq sciences resolve, grantable count 9, grantable exactly one of power XOR passive, power reverse ref `required_science == name`, each grantable appears in exactly one faction's `grantable_sciences` matching `faction_side`, each faction has 3; intrinsic sciences resolve. Powers: `name` == key, reload ticks `ceil(reload_ms * 30 / 1000)`, radius canonical, required_science reverse ref or provider_building required for superweapons, provider building resolves, spawn_ocl OCL resolves, sound/cameo/strings resolve; also mirror `power_params.validate_power_params` footprint invariants (orbital sweep+beam <= radius, missile blast ring `0 <= inner < outer <= radius`, rocket/artillery spread+splash <= radius, airstrike line+damage+spacing <= radius and `bombs_per_jet >= 2`, spawn_ocl spread <= radius and `OCL_` prefix, area_reveal/repair/EMP radius == cursor radius, mine site+blast <= radius with positive radii), pulse divisibility (`duration_ticks % pulse_interval_ticks == 0`), repair total heal == 400, and truthful_desc numeric hints (pulse count, heal total, rocket/shell/mine/bomb counts, interval ticks).
- **Factions/AI/Gamedata/Input:** faction object fields resolve, music events exist, superweapon power resolves; campaigns map ids valid (`[A-Za-z0-9_-]{1,64}`, non-reserved), unique case-insensitively, each `map_id` resolves to a map whose `is_campaign == true` and matches case-insensitively/exactly display name; AI factions keys == factions keys, build_list structures/team prereq/units/base_defense/supply/superweapon/general_powers/skill_set/upgrade_priorities resolve, resource gatherers positive monotonic easy<=normal<=hard, path in `{Center, Flank, Backdoor}`; gamedata `timing.logic_ticks_per_second == 30`, `partition_cell_size == "40"`, ranks consecutive 1..N with monotonic `skill_points_needed`, non-negative `science_points_granted`, rank keys exist, veterancy damage multipliers list length 4 with canonical positive decimals, `skirmish_defaults.default_starting_cash == factions.default_starting_money`; input actions non-empty, bindings non-empty, key non-empty, pairwise unique `(uppercase key, canonical mods sorted unique by '+')`.
- **Audio/Cursors/MappedImages:** audio settings positive/range rules per `media_exporter`; every `sound_effects.files` matches `audio/(sfx|voices)/<stem>.wav` (voices iff stem starts `vo_`), `sounds` same length, `files[i]` matches `sounds[i]`; `speech.file == "audio/speech/<filename>"`; `music.file == "audio/music/<filename>"` with kind in `{ambient, combat, credits, menu, score}`; `eva.side_sounds` non-empty each referencing speech keys; `misc_audio` values in `sound_effects`; weapon/fx/object/power/faction audio refs resolve. Cursors: unique ASCII names whose lowercased form is a canonical stem (`[a-z0-9][a-z0-9_-]*`, non-reserved), 48 entries, default cursor exists, width/height > 0, hotspots inside bounds, frames canonical `cursors/<lower_name>/frame_<idx>.png` contiguous 0..N-1, default_frame/sequence indices in range, `step_jiffies.len() == sequence.len()`, jiffies > 0, fps finite > 0. Mapped images: 200 entries, ASCII case-insensitive unique names, `status == "NONE"`, rect bounds `0 <= left < right <= texture_width`, `0 <= top < bottom <= texture_height`, `width == right-left`, `height == bottom-top`, `texture` canonical `textures/<stem>.png`, `texture_source` non-empty ASCII basename (no path separators) ending `.tga` (original-case exporter source name such as `LoadScreen_Coalition.tga` is valid).
- **Maps & manifest:** validate all 9 map payloads and manifest exactly as Python `validate_map_data` + `validate_maps_manifest`: exact id set and expected PascalCase names (`campaign_china`→`Campaign_China`, etc.), flags (`is_campaign == id.starts_with("campaign_")`, shell map, MP), dims/border limits (width/height ≤ 512, playable ≥ 1, border ≤ 512, cells ≤ 262144, width == playable + 2*border), `height_scale == "0.625"`, `world_xy_factor == "10"`, heights length == cells (typed u8), `tile_class_index` length == cells values `< 3`, 3 terrain classes contiguous with `num_tiles == width^2` (1..=16) and exact texture mapping (`Grass_01`→`terrain/terrain_grass.png`, `Dirt_01`→`terrain/terrain_dirt.png`, `DesertSand_01`→`terrain/terrain_desert_sand.png`, `DesertRock_01`→`terrain/terrain_desert_rock.png`, `Snow_01`→`terrain/terrain_snow.png`, `UrbanAsphalt_01`→`terrain/terrain_urban_asphalt.png`), weather `{NORMAL,SNOW}`, `time_of_day 1..=4`, shadow_color, lighting 4×6 with canonical light decimals abs ≤ 100, water/perimeter trigger invariants (unique names/ids, `surface_z` == canonical max z, points ≥ 3 strict ints abs ≤ 1_000_000, perimeter pairs for 1..max_player, max_player in num_players..=6), objects templates resolve to spawnable `objects.data` entries (never `DefaultThingTemplate`), canonical coordinates abs ≤ 1_000_000, `originalOwner` not duplicated in properties, waypoints sorted unique positive ids, unique names, links sorted unique symmetric/no self/no dangling (symmetry checked with O(N log N) sorted link search), `player_starts` length == num_players ordered 1..N named `Player_N_Start` matching waypoint coords, `initial_camera` named `InitialCameraPosition` matching waypoint, `tech_positions`/`supply_positions` exact object-derived lists, classification counts (3 campaign, 5 MP, 1 shell), manifest sorted by id matching payload fields with exact `data_path`/`preview_path`/`minimap_path` and lowercase 64-hex sha256 strings, and `maps_manifest` `data_sha256` must equal the SHA-256 of the raw `maps/<id>.data` bytes in the loader. Map/manifest string validation rejects embedded NUL bytes (`owner`, `layer_name`, waypoint names/path labels, property keys/values, manifest names) and runs the same forbidden-trademark token scan as `map_exporter._scan_trademarks` over map/manifest strings. `validate_database` on an in-memory `GameDatabase` also serializes the database and scans all string keys/values (catches NUL/trademark mutations without raw bytes).
- Decimal grammars: map coordinates/lighting/`surface_z` use the strict canonical map grammar `-?(0|[1-9][0-9]{0,8})(\.[0-9]{0,5}[1-9])?` (no `-0`, no trailing zero fraction, no exponent/plus, ≤ 6 fractional digits, abs ≤ requested bound). Data-table numeric strings (`weapons`, `objects` timings/scales/offsets, `upgrades.effect`, `gamedata`, `locomotors`) accept plain no-exponent ASCII decimals `-?(0|[1-9][0-9]{0,11})(\.[0-9]{1,12})?` (trailing `.0` is emitted by `data_tables` spec literals; `-0`, leading zeros, exponents, and non-ASCII digits rejected).

## 3. Fixture & Rust tests
- `crates/lc-data/tests/fixtures/data/` contains the 28 canonical `.data` files copied byte-for-byte from a successful `export_godot.py` run (root 19 + `maps/` 9, pure LF, no BOM/CR, canonical JSON). `p1e_database_golden.rs` embeds all 28 with `include_bytes!` and loads through `load_database_from_bytes`.
- Tests must assert: summary counts exactly (28 files, 92 objects, 35 weapons, 10 armors/9 damage types, 7 locomotors, 14 upgrades, 12 sciences/9 grantable, 11 powers, 4 OCLs, 12/19 FX, 41 command sets/125 buttons, 200 mapped images, 48 cursors, 111/28/53/10 audio, 9 maps, 3 campaigns/3 factions); typed lookup values (e.g. `CoalitionMBT` has turret `TURRET`/`PITCH`, muzzle `MUZZLEFX01`, weapon `Wep_CoalitionCannon`; `Upgrade_InfantryCaptureBuilding` is `UnlockCapture`; `SCIENCE_INS_BOUNTY` passive `kill_cost_bounty`; `SP_BallisticMissile` handler `MissileStrike`; emerald map has 1 water polygon `WaterArea_River` and 32400 heights; string lookup returns expected text; `gate_sample_models()` returns 6 models with 4 turreted/2 animated). Assert non-degeneracy (distinct values >1 for weapons/armors etc.).
- `load_database_with` test records the 28 requested relative paths and asserts exact sorted order, and propagates read error as `DataError::ReadFailed { file, message }`.
- Negative tests (mutating JSON via `serde_json::Value` or byte maps, each guarded against unchanged bytes): missing file, extra file, invalid JSON, oversized file (`MAX_DATA_FILE_BYTES + 1`), wrong schema version, unknown JSON field, unknown weapon damage type, removed upgrade effect/mismatched purchase button, science mapped_power mismatch, command ui_kind mismatch, missing string key, duplicate input binding, asymmetric waypoint link, height array length mismatch, unknown map object template, invalid manifest hash, legacy trademark key present, duplicate/tick arithmetic mismatch, non-canonical decimal (`"1.0"`, `"01"`, `"-0"`, `"1e3"`, `"NaN"`). Each expects `DataError::Validation` containing a diagnostic substring (or `MissingFile`/`UnexpectedFile`/`InvalidJson`/`FileTooLarge` as appropriate).
- All tests pass under `cargo test --workspace` in debug and release, 0 ignored; clippy `-D warnings`, fmt, `review_guard.py`.

## 4. `lc-gdext` `DataCatalog` class
```rust
#[derive(GodotClass)]
#[class(base=Node)]
pub struct DataCatalog { /* private fields */ }
#[godot_api]
impl INode for DataCatalog { fn init(base: Base<Node>) -> Self; }
#[godot_api]
impl DataCatalog {
    /// Reads every canonical `.data` through Godot FileAccess (`<data_root>/<rel>`),
    /// size-checked against MAX_DATA_FILE_BYTES, then calls lc_data::load_database_with.
    /// Stores the validated database on success; returns false and records last_error on failure.
    #[func] pub fn load_data(&mut self, data_root: GString) -> bool;
    #[func] pub fn get_last_error(&self) -> GString;
    /// Deterministic JSON of DatabaseSummary plus "ok": true and "loaded": bool.
    #[func] pub fn get_summary_json(&self) -> GString;
    /// Deterministic JSON: {"models":[6 GateSampleModel objects], "audio":{"wav":"audio/sfx/sfx_cannon_heavy.wav","mp3":"audio/music/coalition_ambient_01.mp3"}, "map":{"id":"emerald_crossing","data_path":"maps/emerald_crossing.data","water_polygon":"WaterArea_River","terrain_textures":[6 terrain png paths sorted]}, "shader":"res://shaders/team_color.gdshader"}
    #[func] pub fn get_gate_manifest_json(&self) -> GString;
}
```
- No `std::fs`; use `godot::classes::FileAccess::open(path, ModeFlags::READ)`, check `is_open`, `get_length() <= MAX_DATA_FILE_BYTES`, `get_buffer(len_i64).to_vec()`. Paths use forward slashes; normalize `data_root` by stripping trailing `/` only.
- If `load_data` is called again, replaces database on success; on failure keeps prior `last_error` and returns false. Never panics; all `GString`/JSON conversions are bounded and error-checked.
- `get_summary_json`/`get_gate_manifest_json` return `{"ok":false,"error":...}` JSON if no database loaded. Return JSON built with `serde_json::json!` / `to_string` (deterministic key order via `BTreeMap` or explicit struct; no trailing newline).

## 5. Team-color shader (`godot/shaders/team_color.gdshader`)
```glsl
shader_type spatial;
instance uniform vec4 team_color : source_color = vec4(1.0);
uniform vec4 base_color : source_color = vec4(1.0);
void fragment() { ALBEDO = base_color.rgb * team_color.rgb; }
```
Used by gate on GLB surfaces whose material `resource_name.begins_with("HOUSECOLOR_")`, set via `GeometryInstance3D.set_instance_shader_parameter("team_color", Color(...))`.

## 6. Phase 1 exit gate (`Tests/godot_e2e/phase1_exit_gate.gd` + `scripts/run_godot_phase1_gate.py`)
Driver `scripts/run_godot_phase1_gate.py`:
- `phase1_fixture.build_fixture_assets(assets_in_dir, fonts_dir) -> None` creates a pure-stdlib synthetic asset tree identical in contract to `OrchestratorExportTests` (models via `gen_models.generate_all`, synthetic TGA textures for model manifest + fx + terrain + atlas, MappedImage INI defining every required image padded to the canonical 200 mapped-image contract, 48 ANI cursors, 144 WAV/MP3 audio files with ≥0.1 s WAV clips and a 462-byte clean-room valid ID3+MPEG frame MP3 for Godot's importer, fake valid SFNT DejaVu fonts). Then driver calls `export_godot.export_all(...)` into a temp Godot project (`project.godot`, `.gdextension`, `icon.png`, `scenes/`, `shaders/`, `bin/lc_gdext.dll|liblc_gdext.so` copied from `godot/bin/`, `assets/`, `data/`, `licenses/`, `tests/phase1_exit_gate.gd` copied from `Tests/godot_e2e/`). After export validation, the driver writes an empty `assets/fonts/.gdignore` so Godot's importer does not parse the synthetic SFNT stubs (real fonts are validated by the exporter/tests).
- Writes `export_presets.cfg` with valid `[preset.0]` (name `Phase1Gate`, platform `Linux`, runnable true, export_filter `all_resources`, include_filter covering `*.data,*.gd,*.gdshader`, `[preset.0.options]` with at least one key such as `binary_format/embed_pck=false`) and runs Godot `--headless --path <proj> --import` (never combined with `--quit`), then `--export-pack Phase1Gate <run_dir>/game.pck`.
- Copies compiled GDExtension library into `<run_dir>/bin/` (filename expected by `.gdextension`), makes `game.pck` the only project content, and runs `--headless --main-pack <run_dir>/game.pck --script res://tests/phase1_exit_gate.gd` with `cwd=run_dir`. This proves PCK-only execution (no project directory).
- Scans **all** stdout+stderr of import, export-pack and gate run for generic error markers `ERROR:`, `SCRIPT ERROR`, `Parse Error`, `Failed to load GDExtension`, `Can't open dynamic library`, plus `PHASE1_GATE_FAIL:`. Requires gate return code 0 and `PHASE1_GATE_PASS:` marker. Any failure raises `Phase1GateError`/returns 1. Cleans temp dir unless `--keep-temp`. CLI supports `--godot`, `--keep-temp`. On Linux uses `liblc_gdext.so`, Windows `lc_gdext.dll`.
- Precondition failures (missing godot/bin lib, missing gate script, export failure, godot spawn failure) are reported cleanly with no traceback.

Gate GDScript (headless):
1. `ClassDB.instantiate("DataCatalog")`, add to root; call `load_data("res://data") == true`; parse `get_summary_json()` and assert `ok`, `data_files == 28`, objects 92, weapons 35, upgrades 14, sciences 12, grantable 9, powers 11, maps 9, cursors 48, mapped_images 200, audio 111/28/53/10/..., strings > 1200.
2. Parse `get_gate_manifest_json()`: 6 models (4 with `has_turret=true`, 2 `animated=true`), audio wav/mp3 paths end `.wav`/`.mp3`, map emerald data path, 6 terrain textures.
3. Spawn all 6 GLBs via `load("res://assets/<model_glb>")` PackedScene instantiated under a `Node3D` stage: each has a `MeshInstance3D` descendant; apply team-color `ShaderMaterial` to every HOUSECOLOR surface, set instance shader param `team_color` to a distinct color, verify `get_instance_shader_parameter("team_color")` equals it and at least 6 mesh surfaces got the shader. For turreted models find `TURRET` and `PITCH` MeshInstance3D nodes, verify they exist; rotate turret yaw across frames (`rotation.y = f(frame)`) and verify transform changed (tracks >1 distinct angle). For animated models find `AnimationPlayer`, assert animation names contain exactly `Idle`, `Walk`, `Fire`, `Die`, play each in sequence across frames and verify `current_animation` becomes each and `is_playing()` true with positive length (4/4 clips on each of 2 models = 8 clip plays).
4. Terrain + water: read `res://data/maps/emerald_crossing.data` via `FileAccess` + `JSON.parse_string`; assert `heights.size() == width*height`, `tile_class_index.size() == width*height`, 1 water polygon named `WaterArea_River`. Build an `ArrayMesh` terrain grid from heights (`Vector3(x*10, h*0.625, -y*10)`), assert mesh surface count == 1 and vertex count == width*height; triangulate water polygon via `Geometry2D.triangulate_polygon` on `(x, y)` and build `ArrayMesh` at `y = surface_z ("24")`, assert triangles > 0 and mesh surface count == 1.
5. Audio: `load()` the manifest WAV and MP3 via `res://assets/...`; assert both non-null with length > 0; create `AudioStreamPlayer`, assign and call `play()`, step frames, assert `playing == true` (or stream playback position advanced), then stop. Load one terrain PNG and assert dimensions > 0.
6. Cleanup all instantiated nodes and players (`free`/`queue_free` and let frames settle) so shutdown emits zero leak/resource ERROR lines; print `PHASE1_GATE_PASS: ...` and `quit(0)`. Any failed assertion prints `PHASE1_GATE_FAIL: <detail>` and `quit(1)`; guard `_failed` in `_process` like Phase 0 E2E.

## 7. Python tests (`test_phase1_gate_and_lc_data_fixture.py`)
Pure stdlib, zero skips, temp dirs only. Must test:
- Fixture directory exists with exactly 28 files (matching `ROOT_DATA_FILES` + 9 `maps/<id>.data`), LF/no CR/no BOM, strict JSON with no NaN, canonical JSON round-trip bytes equality, every root table `schema_version == 1` (except mapped_images list), key counts (objects 92, weapons 35, upgrades 14, sciences 12/9 grantable, powers 11, maps 9, cursors 48, mapped images 200, audio events 111/28/53/10), legacy key absent, container types.
- `phase1_fixture` module: deterministic fixture build in temp dir produces required asset count/shape and `export_all` succeeds; run twice? Too slow maybe one call; test helper functions for WAV/MP3/SFNT/TGA valid, plus `export_preset_text`/path helper functions in `run_godot_phase1_gate.py`; test `Phase1GateError` normalization on missing godot path/lib and that `ci_phase0.py` registers the new test module and invokes `run_godot_phase1_gate.py`.
- Static checks on `phase1_exit_gate.gd`/`team_color.gdshader` (e.g. contains required method names/animations/water triangulation, `instance uniform vec4 team_color`, no `set_process(` misuse).
- No syntax/import errors; pure stdlib imports only (no PIL).
