# Spec Card `INC-P1-C` — Gameplay, UI, AI & Localization `.data` Tables Exporter

## Scope & allowed files (STRICT — touch no other files)
1. `tools/asset_gen/export_godot/data_tables.py` (new — pure-stdlib deterministic builder, cross-reference validator, and writer for all 15 gameplay/UI/AI/localization `.data` tables).
2. `tools/asset_gen/tests/godot_port/test_data_tables_exporter.py` (new — pure-stdlib self-contained unit, schema, cross-reference, determinism, negative, and watchdog tests).
3. `scripts/ci_phase0.py` (add `"tools.asset_gen.tests.godot_port.test_data_tables_exporter"` to `GODOT_PORT_TEST_MODULES`).

## NEVER-EDIT
- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `tools/asset_gen/roster.py`, `tools/asset_gen/spec_freeze.py`, `tools/asset_gen/godot_port/*`, `tools/asset_gen/ini/*`, `tools/asset_gen/scripts/gen_scb.py`, `tools/asset_gen/ui/gen_strings.py`, `tools/asset_gen/models/gen_models.py`, `tools/asset_gen/export_godot/{w3d_reader,glb_writer,image_codecs,mapped_images,ani_exporter,texture_exporter,media_exporter}.py`.

## Dependency, hygiene & security rules
- **Pure Python stdlib only** in production modules AND in `test_data_tables_exporter.py`. **NO Pillow, NO `gen_textures` import, NO subprocess in production code.**
- SPDX header `# SPDX-License-Identifier: GPL-3.0-or-later` and pure LF (`\n`) line endings on all new Python files.
- **Zero skipped tests** in `tools/asset_gen/tests/godot_port/`. All tests use `tempfile.TemporaryDirectory()` and never rely on pre-existing `build/`.
- Typed error normalization: `data_tables.py` raises ONLY `DataTablesExportError(ValueError)`.
- Canonical paths (Rule 31): lowercase ASCII stems `[a-z0-9][a-z0-9_-]*` (ASCII check before `.lower()`), blocking Windows reserved device stems (`con`, `prn`, `aux`, `nul`, `com1..9`, `lpt1..9`), forward slashes `/` only, no `..`, no NUL bytes, symlink rejection + `resolve().relative_to()` containment when reading from `w3d_dir`.
- Exact numeric representation: decimal gameplay parameters (`damage`, `attack_range`, `min_range`, `weapon_speed`, armor multipliers, `radius`, `scale`, `build_time_sec`, `power_params`, `upgrade_effects`, locomotor speeds/accel) stored as canonical exact decimal strings (`Decimal`) or exact integers (ticks, costs, counts, basis points).
- Pre-write full validation: build, cross-validate, trademark-scan, and serialize all 15 `.data` payloads in memory BEFORE writing any file to disk (zero partial outputs on failure).
- Deterministic JSON: `sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False`, pure LF (`\n`).
- Trademark firewall: `strings_en.data` MUST omit `GUI:Command&ConquerGenerals`, and forbidden trademark scan (`command\s*&\s*conquer`, `\bc&c\b`, `\bgenerals\b`, `zero\s+hour`, `electronic\s+arts`, `\bea\s+games\b`, case-insensitive) runs over ALL 15 serialized JSON payloads (keys and values).

## Clean-room sources
- `tools/asset_gen/roster.py`
- `tools/asset_gen/ini/{gen_ini_core,gen_ini_combat,gen_ini_objects}.py`
- `tools/asset_gen/scripts/gen_scb.py` (`FACTION_AI_SPECS`)
- `tools/asset_gen/ui/gen_strings.py` (`build_strings`)
- `tools/asset_gen/models/gen_models.py` (temp-dir fallback when `w3d_dir is None`)
- `tools/asset_gen/export_godot/w3d_reader.py` (`read_w3d_file`, `W3dReadError`)
- `tools/asset_gen/godot_port/{ini_reader,command_overlay,power_params,upgrade_effects,spec_constants}.py`

## Contract

### Exported filenames (`DATA_TABLE_FILENAMES`, 15 files, each `"schema_version": 1`)
1. `ai_profiles.data` — `AIData.ini` global tunables + per-faction `America`/`China`/`GLA` `SideInfo` (`resource_gatherers`, `base_defense_structure`, `skill_set`), `SkirmishBuildList`, and `gen_scb.FACTION_AI_SPECS` (`supply_building`, `superweapon`, `general_powers`, `upgrade_priorities` with radar upgrade first, `teams`).
2. `armor.data` — sorted 9 `damage_types` and all 10 `armors` with `raw_multipliers` and `resolved_multipliers` (`DEFAULT` fallback).
3. `commands.data` — `build_godot_command_overlay` output: 125 `command_buttons` (each mapped exhaustively via `UI_COMMAND_KIND_MAP` to typed `ui_kind`), 41 `command_sets` (<=18 slots, unique buttons), `object_command_set_overrides`, `max_slots: 18`.
4. `factions.data` — 3 playable factions (`uses_power`, `intrinsic_sciences`, 3 `grantable_sciences`, `initial_science_purchase_points = 2`, `superweapon_building`, `superweapon_power`, colors, music, images), 8 `multiplayer_colors`, 4 `starting_money_choices` (unique `default_starting_money = 10000`), `multiplayer_settings`, 3 `campaigns` (with `map_id`).
5. `fx.data` — 12 `fx_lists`, 19 `particle_systems` (`texture` normalized to `<lower_stem>.png`), `damage_fx` (`DefaultDamageFX`).
6. `gamedata.data` — `timing`, `economy`, `construction`, `camera`, `partition_cell_size`, `move_hint_name`, 5 `ranks`, `capture` (`CAPTURE_PARAMS`), `veterancy`, `player_kill_xp`, `skirmish_defaults`, `water_sets`, `weather`, `lod_presets`, `credits`.
7. `input_defaults.data` — 63 pairwise-unique `(key, mods)` actions (25 core + 30 control groups + 8 bookmarks) + mouse/UX settings from `PORT_DEFINED["controls"]` and `Mouse.ini`.
8. `locomotors.data` — all 7 locomotors with typed structured fields.
9. `objects.data` — all 92 `Object` templates (1 `DefaultThingTemplate` + 32 buildings + 39 units + 20 world objects) with explicit `can_build`, `harvest_boxes`/`max_boxes` (`CoalitionSupplyVTOL=6`, `SyndicateSupplyTruck=3`, `InsurgentWorker=2`), `can_capture` (exact 4 units), `SUPPLY_SOURCE` in `SupplyDock.kind_of`, Godot overlay `command_set` (`SyndicateCyberOp -> CS_UnitBasic_Capture`), W3D `weapon_mount` (23 turreted / 38 muzzled, `barrel_count`, turret/pitch rates), `model_glb`, `auto_deposit`, `heal_aura` (`active_in_port=True`), `supply_source_boxes`, `garrison_max`, `transport_slots`, `production`, `demo_trap`, `physics_mass`, `lifetime_ticks`, `death_fx`, `death_ocl`, `modules`.
10. `ocl.data` — all 4 OCLs with typed `entries`.
11. `powers.data` — all 11 powers merging `SpecialPower.ini` + `provider_building` + `POWER_EFFECT_PARAMS` (`validate_power_params` clean) + `targeting_rules` + `schedule_rules`.
12. `sciences.data` — all 12 sciences (3 intrinsic + 9 grantable, each bound to EXACTLY one power or passive effect) with `cameo` override (`SCIENCE_INS_BOUNTY -> Cam_SH_Crate`).
13. `strings_en.data` — `locale: "en"`, `gen_strings.build_strings()` (or `strings_map`), omitting `GUI:Command&ConquerGenerals`, applying `GODOT_EXTRA_STRINGS`, `TRUTHFUL_DESC_OVERRIDES`, `UPGRADE:{u}_DESC`, `SCIENCE:{s}_DESC`, and `SP:{p}_DESC`.
14. `upgrades.data` — all 14 upgrades merging `Upgrade.ini` + `UPGRADE_EFFECTS` (`prereq`, `effect`, `truthful_desc`) + `purchase_sites`.
15. `weapons.data` — all 35 weapons with `delay_ticks`, `clip_reload_ticks`, `hitscan`, exact decimal strings, anti-ground/air flags, FX/sound refs, `radius_damage_affects`.

### Public API
- `extract_weapon_mounts_from_w3d_dir(w3d_dir: Path, model_names: Collection[str]) -> Dict[str, Dict[str, object]]`
- `build_all_data_tables(*, w3d_dir: Optional[Path] = None, ini_files: Optional[Mapping[str, str]] = None, strings_map: Optional[Mapping[str, str]] = None) -> Dict[str, Dict[str, object]]`
- `validate_data_tables(tables: Mapping[str, Mapping[str, object]]) -> None`
- `export_data_tables(data_out: Path, *, w3d_dir: Optional[Path] = None, ini_files: Optional[Mapping[str, str]] = None, strings_map: Optional[Mapping[str, str]] = None) -> Dict[str, object]`
