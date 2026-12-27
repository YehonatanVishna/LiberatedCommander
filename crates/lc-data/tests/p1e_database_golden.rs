// SPDX-License-Identifier: GPL-3.0-or-later
//! Golden loader/validator tests for all 28 exported `.data` files (`INC-P1-E`).

use std::collections::{BTreeMap, BTreeSet};

use lc_data::{
    DataError, EXPECTED_MAP_IDS, GameDatabase, MAX_DATA_FILE_BYTES, PowerParams, ROOT_DATA_FILES,
    SciencePassiveEffect, StringKeyLike, TemplateId, UpgradeEffect, load_database_from_bytes,
    load_database_with,
};
use serde_json::{Value, json};

const FIXTURE_FILES: [(&str, &[u8]); 28] = [
    (
        "ai_profiles.data",
        include_bytes!("fixtures/data/ai_profiles.data"),
    ),
    ("armor.data", include_bytes!("fixtures/data/armor.data")),
    (
        "audio_events.data",
        include_bytes!("fixtures/data/audio_events.data"),
    ),
    (
        "commands.data",
        include_bytes!("fixtures/data/commands.data"),
    ),
    ("cursors.data", include_bytes!("fixtures/data/cursors.data")),
    (
        "factions.data",
        include_bytes!("fixtures/data/factions.data"),
    ),
    ("fx.data", include_bytes!("fixtures/data/fx.data")),
    (
        "gamedata.data",
        include_bytes!("fixtures/data/gamedata.data"),
    ),
    (
        "input_defaults.data",
        include_bytes!("fixtures/data/input_defaults.data"),
    ),
    (
        "locomotors.data",
        include_bytes!("fixtures/data/locomotors.data"),
    ),
    (
        "mapped_images.data",
        include_bytes!("fixtures/data/mapped_images.data"),
    ),
    (
        "maps_manifest.data",
        include_bytes!("fixtures/data/maps_manifest.data"),
    ),
    ("objects.data", include_bytes!("fixtures/data/objects.data")),
    ("ocl.data", include_bytes!("fixtures/data/ocl.data")),
    ("powers.data", include_bytes!("fixtures/data/powers.data")),
    (
        "sciences.data",
        include_bytes!("fixtures/data/sciences.data"),
    ),
    (
        "strings_en.data",
        include_bytes!("fixtures/data/strings_en.data"),
    ),
    (
        "upgrades.data",
        include_bytes!("fixtures/data/upgrades.data"),
    ),
    ("weapons.data", include_bytes!("fixtures/data/weapons.data")),
    (
        "maps/campaign_china.data",
        include_bytes!("fixtures/data/maps/campaign_china.data"),
    ),
    (
        "maps/campaign_gla.data",
        include_bytes!("fixtures/data/maps/campaign_gla.data"),
    ),
    (
        "maps/campaign_usa.data",
        include_bytes!("fixtures/data/maps/campaign_usa.data"),
    ),
    (
        "maps/dustbowl_valley.data",
        include_bytes!("fixtures/data/maps/dustbowl_valley.data"),
    ),
    (
        "maps/emerald_crossing.data",
        include_bytes!("fixtures/data/maps/emerald_crossing.data"),
    ),
    (
        "maps/frostline_ridge.data",
        include_bytes!("fixtures/data/maps/frostline_ridge.data"),
    ),
    (
        "maps/iron_metropolis.data",
        include_bytes!("fixtures/data/maps/iron_metropolis.data"),
    ),
    (
        "maps/shellmapliberatedcommander.data",
        include_bytes!("fixtures/data/maps/shellmapliberatedcommander.data"),
    ),
    (
        "maps/six_peaks_basin.data",
        include_bytes!("fixtures/data/maps/six_peaks_basin.data"),
    ),
];

fn fixture_bytes() -> BTreeMap<String, Vec<u8>> {
    FIXTURE_FILES
        .iter()
        .map(|(name, bytes)| ((*name).to_string(), bytes.to_vec()))
        .collect()
}

fn expect_validation(result: Result<GameDatabase, DataError>, needle: &str) -> Result<(), String> {
    match result {
        Err(DataError::Validation(errors)) => {
            if errors.iter().any(|msg| msg.contains(needle)) {
                Ok(())
            } else {
                Err(format!(
                    "validation errors did not contain {needle:?}: {errors:?}"
                ))
            }
        }
        other => Err(format!(
            "expected validation error containing {needle:?}, got {other:?}"
        )),
    }
}

fn expect_validation_unit(result: Result<(), DataError>, needle: &str) -> Result<(), String> {
    match result {
        Err(DataError::Validation(errors)) if errors.iter().any(|msg| msg.contains(needle)) => {
            Ok(())
        }
        other => Err(format!(
            "expected validation error containing {needle:?}, got {other:?}"
        )),
    }
}

fn update_manifest_hash(files: &mut BTreeMap<String, Vec<u8>>, map_id: &str) -> Result<(), String> {
    let path = format!("maps/{map_id}.data");
    let bytes = files
        .get(&path)
        .ok_or_else(|| format!("missing map file {path}"))?;
    let hash = lc_data::sha256_hex(bytes);
    mutate_json(files, "maps_manifest.data", |v| {
        if let Some(entries) = v["maps"].as_array_mut() {
            for entry in entries {
                if entry["id"] == json!(map_id) {
                    entry["data_sha256"] = json!(hash);
                }
            }
        }
    })
}

fn load_mutated_map(
    map_id: &str,
    func: impl FnOnce(&mut Value),
) -> Result<GameDatabase, DataError> {
    let mut files = fixture_bytes();
    let path = format!("maps/{map_id}.data");
    if let Err(message) = mutate_json(&mut files, &path, func) {
        return Err(DataError::Validation(vec![message]));
    }
    if let Err(message) = update_manifest_hash(&mut files, map_id) {
        return Err(DataError::Validation(vec![message]));
    }
    load_database_from_bytes(&files)
}

fn mutate_json(
    files: &mut BTreeMap<String, Vec<u8>>,
    name: &str,
    func: impl FnOnce(&mut Value),
) -> Result<(), String> {
    let original = files
        .get(name)
        .cloned()
        .ok_or_else(|| format!("fixture missing {name}"))?;
    let mut value: Value = serde_json::from_slice(&original).map_err(|e| e.to_string())?;
    func(&mut value);
    let mutated = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    if mutated == original {
        return Err(format!("mutation of {name} did not change bytes"));
    }
    files.insert(name.to_string(), mutated);
    Ok(())
}

fn load_mutated(name: &str, func: impl FnOnce(&mut Value)) -> Result<GameDatabase, DataError> {
    let mut files = fixture_bytes();
    if let Err(message) = mutate_json(&mut files, name, func) {
        return Err(DataError::Validation(vec![message]));
    }
    load_database_from_bytes(&files)
}

#[test]
fn fixture_database_loads_and_summary_counts() -> Result<(), String> {
    let files = fixture_bytes();
    let db = load_database_from_bytes(&files).map_err(|e| e.to_string())?;
    let summary = db.summary();
    let expected_checks = [
        ("data_files", summary.data_files, 28),
        ("objects", summary.objects, 92),
        ("weapons", summary.weapons, 35),
        ("armors", summary.armors, 10),
        ("damage_types", summary.damage_types, 9),
        ("locomotors", summary.locomotors, 7),
        ("upgrades", summary.upgrades, 14),
        ("sciences", summary.sciences, 12),
        ("grantable_sciences", summary.grantable_sciences, 9),
        ("powers", summary.powers, 11),
        ("ocls", summary.ocls, 4),
        ("fx_lists", summary.fx_lists, 12),
        ("particle_systems", summary.particle_systems, 19),
        ("command_buttons", summary.command_buttons, 125),
        ("command_sets", summary.command_sets, 41),
        ("mapped_images", summary.mapped_images, 200),
        ("cursors", summary.cursors, 48),
        ("audio_events", summary.audio_events, 111),
        ("speech", summary.speech, 28),
        ("eva_events", summary.eva_events, 53),
        ("music_tracks", summary.music_tracks, 10),
        ("maps", summary.maps, 9),
        ("campaigns", summary.campaigns, 3),
        ("factions", summary.factions, 3),
    ];
    for (label, actual, expected) in expected_checks {
        if actual != expected {
            return Err(format!("{label}: expected {expected}, got {actual}"));
        }
    }
    if summary.strings < 1200 {
        return Err(format!("unexpectedly few strings: {}", summary.strings));
    }
    // Non-degeneracy: tables contain genuinely distinct values across entries.
    let weapon_damages: BTreeSet<&str> = db
        .weapons
        .weapons
        .values()
        .map(|w| w.damage.as_str())
        .collect();
    let weapon_damage_types: BTreeSet<&str> = db
        .weapons
        .weapons
        .values()
        .map(|w| w.damage_type.as_str())
        .collect();
    let armor_profiles: BTreeSet<String> = db
        .armors
        .armors
        .values()
        .map(|a| format!("{:?}", a.resolved_multipliers))
        .collect();
    let object_models: BTreeSet<&str> = db
        .objects
        .objects
        .values()
        .map(|o| o.model.as_str())
        .collect();
    let strings = db.strings.strings.values().collect::<BTreeSet<_>>();
    if weapon_damages.len() < 10
        || weapon_damage_types.len() < 5
        || armor_profiles.len() < 5
        || object_models.len() < 50
        || strings.len() < 1000
    {
        return Err(format!(
            "fixture appears degenerate: damages={} types={} armor_profiles={} models={} distinct_strings={}",
            weapon_damages.len(),
            weapon_damage_types.len(),
            armor_profiles.len(),
            object_models.len(),
            strings.len()
        ));
    }
    let key_like = StringKeyLike::new("free-form-key");
    if key_like.as_str() != "free-form-key" || key_like.to_string() != "free-form-key" {
        return Err("StringKeyLike newtype behavior mismatch".to_string());
    }
    Ok(())
}

#[test]
fn typed_lookups_and_gate_manifest() -> Result<(), String> {
    let files = fixture_bytes();
    let db = load_database_from_bytes(&files).map_err(|e| e.to_string())?;

    let mbt = db
        .object(&TemplateId::new("CoalitionMBT"))
        .ok_or("CoalitionMBT missing")?;
    if !mbt.weapon_mount.has_turret
        || mbt.weapon_mount.turret_pivot.as_deref() != Some("TURRET")
        || mbt.weapon_mount.pitch_pivot.as_deref() != Some("PITCH")
        || mbt.weapon_mount.muzzle_pivots.len() != 1
        || mbt
            .weapon_mount
            .muzzle_pivots
            .first()
            .map(|m| m.name.as_str())
            != Some("MUZZLEFX01")
    {
        return Err(format!(
            "unexpected CoalitionMBT mount: {:?}",
            mbt.weapon_mount
        ));
    }
    let weapon_id = mbt
        .weapon_slots
        .get("PRIMARY")
        .ok_or("CoalitionMBT missing PRIMARY weapon")?
        .clone();
    let weapon = db.weapon(&weapon_id).ok_or("Wep_CoalitionCannon missing")?;
    if weapon.damage_type.as_str() != "ARMOR_PIERCING" || weapon.damage != "68" {
        return Err(format!("unexpected weapon data: {:?}", weapon));
    }
    if weapon.delay_ticks != 48 || weapon.delay_ms != 1600 {
        return Err(format!(
            "unexpected cannon timing {}ms -> {} ticks",
            weapon.delay_ms, weapon.delay_ticks
        ));
    }
    if db.armor(&lc_data::ArmorId::new("ArmorInfantry")).is_none() {
        return Err("ArmorInfantry missing".to_string());
    }
    if db
        .locomotor(&lc_data::LocomotorId::new("LocoJet"))
        .and_then(|l| l.min_speed.clone())
        .is_none()
    {
        return Err("LocoJet missing min_speed".to_string());
    }

    let capture = db
        .upgrade(&lc_data::UpgradeId::new("Upgrade_InfantryCaptureBuilding"))
        .ok_or("capture upgrade missing")?;
    if !matches!(capture.effect, UpgradeEffect::UnlockCapture(_)) {
        return Err("capture upgrade effect mismatch".to_string());
    }
    let fanaticism = db
        .upgrade(&lc_data::UpgradeId::new("Upgrade_Fanaticism"))
        .ok_or("fanaticism missing")?;
    if fanaticism.prereq.as_ref().map(|p| p.as_str()) != Some("Upgrade_Nationalism") {
        return Err("fanaticism prereq mismatch".to_string());
    }

    let bounty = db
        .science(&lc_data::ScienceId::new("SCIENCE_INS_BOUNTY"))
        .ok_or("SCIENCE_INS_BOUNTY missing")?;
    let passive: &SciencePassiveEffect = bounty
        .passive_effect
        .as_ref()
        .ok_or("bounty passive missing")?;
    if passive.kind != "kill_cost_bounty"
        || passive.params.bounty_fraction != "0.2"
        || passive.params.rounding != "ceil"
    {
        return Err(format!("unexpected bounty passive: {passive:?}"));
    }

    let missile = db
        .power(&lc_data::PowerId::new("SP_BallisticMissile"))
        .ok_or("SP_BallisticMissile missing")?;
    match &missile.power_params {
        PowerParams::MissileStrike {
            blast_rings,
            flight_ticks,
            launch_delay_ticks,
            ..
        } => {
            if blast_rings.len() != 3 || *flight_ticks != 150 || *launch_delay_ticks != 30 {
                return Err(format!(
                    "unexpected missile params rings={} flight={} launch={}",
                    blast_rings.len(),
                    flight_ticks,
                    launch_delay_ticks
                ));
            }
        }
        other => return Err(format!("unexpected missile handler: {other:?}")),
    }

    let emerald = db.map("emerald_crossing").ok_or("emerald map missing")?;
    if emerald.heights.len() != 32_400
        || emerald.water_polygons.len() != 1
        || emerald.water_polygons.first().map(|w| w.name.as_str()) != Some("WaterArea_River")
        || emerald.terrain_classes.len() != 3
    {
        return Err("emerald map content mismatch".to_string());
    }
    let text = db.text("GUI:AddCash").ok_or("GUI:AddCash string missing")?;
    if text != "+$%d" {
        return Err(format!("GUI:AddCash expected '+$%d', got {text:?}"));
    }
    if db.mapped_image("Cam_SH_Flag").is_none() {
        return Err("Cam_SH_Flag mapped image missing".to_string());
    }

    let samples = db
        .gate_sample_models()
        .ok_or("gate sample models missing")?;
    if samples.len() != 6
        || samples.iter().filter(|m| m.has_turret).count() != 4
        || samples.iter().filter(|m| m.animated).count() != 2
    {
        return Err(format!("unexpected gate samples: {samples:?}"));
    }
    Ok(())
}

#[test]
fn reader_order_and_error_propagation() -> Result<(), String> {
    let files = fixture_bytes();
    let mut requested = Vec::new();
    let db = load_database_with(|path| {
        requested.push(path.to_string());
        files
            .get(path)
            .cloned()
            .ok_or_else(|| "not found".to_string())
    })
    .map_err(|e| e.to_string())?;
    if db.summary().objects != 92 {
        return Err("reader-loaded database summary mismatch".to_string());
    }
    let expected_roots: Vec<String> = ROOT_DATA_FILES.iter().map(|s| (*s).to_string()).collect();
    let expected_maps: Vec<String> = EXPECTED_MAP_IDS
        .iter()
        .map(|id| format!("maps/{id}.data"))
        .collect();
    let mut expected = expected_roots;
    expected.extend(expected_maps);
    if requested != expected {
        return Err(format!(
            "reader call order mismatch: got {} entries",
            requested.len()
        ));
    }

    let mut call_count = 0_usize;
    let err = load_database_with(|path| {
        call_count += 1;
        if path == "weapons.data" {
            Err("boom".to_string())
        } else {
            files
                .get(path)
                .cloned()
                .ok_or_else(|| "not found".to_string())
        }
    })
    .err();
    match err {
        Some(DataError::ReadFailed { file, message })
            if file == "weapons.data" && message == "boom" =>
        {
            if call_count != 19 {
                return Err(format!(
                    "expected stop after weapons.data at call 19, got {call_count}"
                ));
            }
        }
        other => return Err(format!("unexpected read failure result: {other:?}")),
    }
    Ok(())
}

#[test]
fn negative_file_set_and_parse_errors() -> Result<(), String> {
    let mut files = fixture_bytes();
    files.remove("armor.data");
    if !matches!(
        load_database_from_bytes(&files),
        Err(DataError::MissingFile(file)) if file == "armor.data"
    ) {
        return Err("missing file was not rejected".to_string());
    }

    let mut files = fixture_bytes();
    files.insert("extra.data".to_string(), b"{}".to_vec());
    if !matches!(
        load_database_from_bytes(&files),
        Err(DataError::UnexpectedFile(file)) if file == "extra.data"
    ) {
        return Err("unexpected file was not rejected".to_string());
    }

    let mut files = fixture_bytes();
    files.insert("armor.data".to_string(), b"{".to_vec());
    if !matches!(
        load_database_from_bytes(&files),
        Err(DataError::InvalidJson { file, .. }) if file == "armor.data"
    ) {
        return Err("invalid JSON was not rejected".to_string());
    }

    let mut files = fixture_bytes();
    files.insert(
        "armor.data".to_string(),
        vec![b' '; MAX_DATA_FILE_BYTES + 1],
    );
    if !matches!(
        load_database_from_bytes(&files),
        Err(DataError::FileTooLarge { file, size }) if file == "armor.data" && size == MAX_DATA_FILE_BYTES + 1
    ) {
        return Err("oversized file was not rejected".to_string());
    }

    let mut files = fixture_bytes();
    mutate_json(&mut files, "objects.data", |v| {
        v["objects"]["CoalitionMBT"]["unknown_extra_field"] = json!(true);
    })?;
    if !matches!(
        load_database_from_bytes(&files),
        Err(DataError::InvalidJson { file, .. }) if file == "objects.data"
    ) {
        return Err("unknown JSON field was not rejected".to_string());
    }
    Ok(())
}

#[test]
fn negative_cross_reference_validation() -> Result<(), String> {
    expect_validation(
        load_mutated("armor.data", |v| v["schema_version"] = json!(2)),
        "schema_version",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["damage_type"] = json!("BOGUS");
        }),
        "damage_type",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["delay_ticks"] = json!(11);
        }),
        "delay_ticks",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["attack_range"] = json!("1e3");
        }),
        "non-canonical",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["min_range"] = json!("01");
        }),
        "non-canonical",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["damage"] = json!("-0");
        }),
        "non-canonical",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["damage_radius"] = json!("1e3");
        }),
        "non-canonical",
    )?;
    let nan_result = load_mutated("weapons.data", |v| {
        v["weapons"]["Wep_CoalitionCannon"]["weapon_speed"] = json!("NaN");
    });
    match nan_result {
        Err(DataError::Validation(errors))
            if errors
                .iter()
                .any(|msg| msg.contains("weapon_speed") && msg.contains("non-canonical")) => {}
        other => return Err(format!("NaN weapon_speed not rejected: {other:?}")),
    }
    Ok(())
}

#[test]
fn negative_commands_upgrades_sciences_strings_inputs() -> Result<(), String> {
    expect_validation(
        load_mutated("upgrades.data", |v| {
            v["upgrades"]["Upgrade_InfantryCaptureBuilding"]["purchase_sites"]["button"] =
                json!("Command_Sell");
        }),
        "purchase button target_upgrade mismatch",
    )?;
    let bad_effect = load_mutated("upgrades.data", |v| {
        v["upgrades"]["Upgrade_Fanaticism"]["effect"] = json!({"kind": "bogus", "params": {}});
    });
    match bad_effect {
        Err(DataError::InvalidJson { file, .. }) if file == "upgrades.data" => {}
        other => return Err(format!("bad upgrade effect kind not rejected: {other:?}")),
    }
    expect_validation(
        load_mutated("sciences.data", |v| {
            v["sciences"]["SCIENCE_COA_RECON"]["mapped_power"] = json!("SP_OrbitalBeam");
        }),
        "required_science mismatch",
    )?;
    expect_validation(
        load_mutated("commands.data", |v| {
            v["command_buttons"]["Command_Sell"]["ui_kind"] = json!("Stop");
        }),
        "ui_kind",
    )?;
    expect_validation(
        load_mutated("strings_en.data", |v| {
            if let Some(map) = v["strings"].as_object_mut() {
                map.remove("OBJECT:CoalitionMBT");
            }
        }),
        "missing string key",
    )?;
    expect_validation(
        load_mutated("input_defaults.data", |v| {
            v["actions"]["attack_move"] = json!([{"key": "0", "mods": ""}]);
        }),
        "duplicate binding",
    )?;
    expect_validation(
        load_mutated("strings_en.data", |v| {
            v["strings"]["GUI:Command&ConquerGenerals"] = json!("legacy");
        }),
        "legacy forbidden key",
    )?;
    expect_validation(
        load_mutated("factions.data", |v| {
            v["factions"]["America"]["starting_building"] = json!("MissingBuilding");
        }),
        "unknown starting_building",
    )?;
    Ok(())
}

#[test]
fn decimal_precision_and_nonnegative_acceptance() -> Result<(), String> {
    expect_validation(
        load_mutated("upgrades.data", |v| {
            v["upgrades"]["Upgrade_CoalitionRadar"]["build_time_sec"] = json!("0.0333334");
            v["upgrades"]["Upgrade_CoalitionRadar"]["build_ticks"] = json!(1);
        }),
        "build_ticks",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["attack_range"] = json!("0.0000001");
            v["weapons"]["Wep_CoalitionCannon"]["min_range"] = json!("0.0000002");
        }),
        "min_range exceeds attack_range",
    )?;
    expect_validation(
        load_mutated("gamedata.data", |v| {
            v["camera"]["fov_deg"] = json!("1000000000000");
        }),
        "non-canonical decimal",
    )?;
    // Data-table decimals are not capped at the map coordinate bound (12 int digits allowed).
    let large_decimal = load_mutated("weapons.data", |v| {
        v["weapons"]["Wep_CoalitionCannon"]["damage"] = json!("999999999999");
    });
    if large_decimal.is_err() {
        return Err(format!(
            "valid 12-digit table decimal rejected: {:?}",
            large_decimal.err()
        ));
    }
    // Zero lifetime_ticks is emitted by the exporter for MinLifetime=0 and is valid.
    let zero_lifetime = load_mutated("objects.data", |v| {
        v["objects"]["GenericDebris"]["lifetime_ticks"] = json!(0);
    });
    if zero_lifetime.is_err() {
        return Err(format!(
            "zero lifetime_ticks rejected: {:?}",
            zero_lifetime.err()
        ));
    }
    // Tiny negative offset is valid grammar and must not be truncated to zero.
    let ok = load_mutated("objects.data", |v| {
        v["objects"]["CoalitionMBT"]["weapon_mount"]["muzzle_pivots"][0]["offset_godot"][0] =
            json!("-0.0000001");
    });
    if ok.is_err() {
        return Err(format!(
            "valid tiny negative offset rejected: {:?}",
            ok.err()
        ));
    }
    // Non-negative zero values are accepted for weapon_speed and mount rates.
    let zero_ok = load_mutated("weapons.data", |v| {
        v["weapons"]["Wep_CoalitionCannon"]["weapon_speed"] = json!("0");
    });
    if zero_ok.is_err() {
        return Err(format!("zero weapon_speed rejected: {:?}", zero_ok.err()));
    }
    let zero_mount = load_mutated("objects.data", |v| {
        v["objects"]["CoalitionMBT"]["weapon_mount"]["pitch_rate_deg_per_sec"] = json!("0");
        v["objects"]["CoalitionMBT"]["weapon_mount"]["turret_turn_rate_deg_per_sec"] = json!("0");
    });
    if zero_mount.is_err() {
        return Err(format!("zero mount rates rejected: {:?}", zero_mount.err()));
    }
    Ok(())
}

fn load_with_timeout(
    files: BTreeMap<String, Vec<u8>>,
    timeout_secs: u64,
) -> Result<Result<GameDatabase, DataError>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = load_database_from_bytes(&files);
        let _ = tx.send(result);
    });
    match rx.recv_timeout(std::time::Duration::from_secs(timeout_secs)) {
        Ok(result) => Ok(result),
        Err(_) => Err(format!(
            "validation did not complete within {timeout_secs}s watchdog"
        )),
    }
}

fn expect_validation_timeout(
    name: &str,
    func: impl FnOnce(&mut Value),
    needle: &str,
) -> Result<(), String> {
    let mut files = fixture_bytes();
    mutate_json(&mut files, name, func)?;
    let result = load_with_timeout(files, 5)?;
    expect_validation(result, needle)
}

#[test]
fn overflow_and_validation_dos_inputs_do_not_panic_or_hang() -> Result<(), String> {
    // i64::MIN in polygon point coordinates must not negate-overflow in debug builds.
    expect_validation_timeout(
        "maps/emerald_crossing.data",
        |v| {
            v["water_polygons"][0]["points"][0][0] = json!(i64::MIN);
        },
        "point coordinate out of bounds",
    )?;
    // i64::MIN/positive right in mapped image rect must not overflow subtraction.
    expect_validation_timeout(
        "mapped_images.data",
        |v| {
            v[0]["left"] = json!(i64::MIN);
            v[0]["right"] = json!(1);
        },
        "rect",
    )?;
    // Huge perimeter player value must not drive unbounded pair enumeration.
    expect_validation_timeout(
        "maps/emerald_crossing.data",
        |v| {
            v["perimeter_triggers"][0]["player"] = json!(i64::MAX);
        },
        "perimeter",
    )?;
    // Huge repair-zone tick values must not overflow total-heal multiplication.
    expect_validation_timeout(
        "powers.data",
        |v| {
            v["powers"]["SP_InsurgentRepair"]["power_params"]["duration_ticks"] =
                json!(i64::MAX - (i64::MAX % 15));
            v["powers"]["SP_InsurgentRepair"]["power_params"]["heal_per_pulse"] = json!(i64::MAX);
        },
        "repair_zone total heal",
    )?;
    Ok(())
}

#[test]
fn negative_round3_root_trademark_nul_and_misc_audio() -> Result<(), String> {
    expect_validation(
        load_mutated("strings_en.data", |v| {
            v["strings"]["GUI:AddCash"] = json!("Command & Conquer");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("strings_en.data", |v| {
            v["strings"]["GUI:AddCash"] = json!("bad\u{0}value");
        }),
        "embedded NUL",
    )?;
    expect_validation(
        load_mutated("factions.data", |v| {
            v["factions"]["America"]["display_name"] = json!("Generals");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["objects"][0]["properties"] = json!({"note": "C&CGenerals"});
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["objects"][0]["owner"] = json!("zero\u{00a0}hour");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["initial_camera"]["name"] = json!("Command & Conquer");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["objects"][0]["owner"] = json!("Command\u{00a0}&\u{00a0}Conquer");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("mapped_images.data", |v| {
            v[0]["name"] = json!("BarButton\u{0}Bad");
        }),
        "embedded NUL",
    )?;
    expect_validation(
        load_mutated("mapped_images.data", |v| {
            v[0]["texture_source"] = json!("ui_atlas\u{0}.tga");
        }),
        "embedded NUL",
    )?;
    // Unicode/case-fold and control-whitespace variants rejected by Python's regex.
    expect_validation(
        load_mutated("strings_en.data", |v| {
            v["strings"]["GUI:AddCash"] = json!("general\u{017f}");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("strings_en.data", |v| {
            v["strings"]["GUI:AddCash"] = json!("electron\u{0131}c arts");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("strings_en.data", |v| {
            v["strings"]["GUI:AddCash"] = json!("zero\u{001c}hour");
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["initial_camera"]["name"] = json!("Command & Conquer");
        }),
        "forbidden trademark text",
    )?;
    // Duplicate JSON object keys must still be scanned (streaming visitor, no dedupe).
    let mut files = fixture_bytes();
    let original = files
        .get("strings_en.data")
        .cloned()
        .ok_or("strings fixture missing")?;
    let original_text = String::from_utf8(original.clone()).map_err(|e| e.to_string())?;
    let needle = "\"GUI:AddCash\":\"+$%d\"";
    let replacement = "\"GUI:AddCash\":\"Command & Conquer\",\"GUI:AddCash\":\"+$%d\"";
    if !original_text.contains(needle) {
        return Err("fixture needle missing for duplicate-key test".to_string());
    }
    let mutated_text = original_text.replacen(needle, replacement, 1);
    let mutated_bytes = mutated_text.into_bytes();
    if mutated_bytes == original {
        return Err("duplicate-key mutation changed nothing".to_string());
    }
    files.insert("strings_en.data".to_string(), mutated_bytes);
    expect_validation(load_database_from_bytes(&files), "forbidden trademark text")?;
    // misc_audio is reference-validated only (no exact count contract).
    let without_misc = load_mutated("audio_events.data", |v| {
        if let Some(map) = v["misc_audio"].as_object_mut() {
            map.remove("AircraftWheelScreech");
        }
    });
    if let Err(err) = without_misc {
        return Err(format!("valid reduced misc_audio rejected: {err:?}"));
    }
    // Public validate_database on an in-memory mutated database must also catch banned strings.
    let mut db = load_database_from_bytes(&fixture_bytes()).map_err(|e| e.to_string())?;
    db.strings
        .strings
        .insert("GUI:AddCash".to_string(), "Command & Conquer".to_string());
    expect_validation_unit(lc_data::validate_database(&db), "forbidden trademark text")?;
    let mut db2 = load_database_from_bytes(&fixture_bytes()).map_err(|e| e.to_string())?;
    db2.strings
        .strings
        .insert("GUI:AddCash".to_string(), "bad\u{0}text".to_string());
    expect_validation_unit(lc_data::validate_database(&db2), "embedded NUL")?;
    Ok(())
}

#[test]
fn negative_lookup_and_gate_contract_mutations() -> Result<(), String> {
    expect_validation(
        load_mutated("sciences.data", |v| {
            v["sciences"]["SCIENCE_INS_BOUNTY"]["passive_effect"]["params"]["skip_under_construction"] =
                json!(false);
        }),
        "skip_under_construction",
    )?;
    expect_validation(
        load_mutated("sciences.data", |v| {
            v["sciences"]["SCIENCE_INS_BOUNTY"]["passive_effect"]["params"]["bounty_fraction"] =
                json!("0.3");
        }),
        "bounty_fraction",
    )?;
    expect_validation(
        load_mutated("sciences.data", |v| {
            v["sciences"]["SCIENCE_INS_BOUNTY"]["passive_effect"]["point_cost"] = json!(2);
            v["sciences"]["SCIENCE_INS_BOUNTY"]["point_cost"] = json!(2);
        }),
        "point_cost",
    )?;
    expect_validation(
        load_mutated("sciences.data", |v| {
            v["sciences"]["SCIENCE_COA_RECON"]["mapped_power"] = json!(null);
            v["sciences"]["SCIENCE_COA_RECON"]["passive_effect"] = json!({
                "kind": "kill_cost_bounty",
                "params": {
                    "bounty_fraction": "0.2",
                    "popup_text_key": "GUI:AddCash",
                    "rounding": "ceil",
                    "skip_under_construction": true
                },
                "point_cost": 1,
                "truthful_desc": "wrong science"
            });
        }),
        "unexpected passive effect",
    )?;
    expect_validation(
        load_mutated("objects.data", |v| {
            v["objects"]["CoalitionMBT"]["model_glb"] = json!("models/uv_coa_htank.glb");
        }),
        "does not match model",
    )?;
    expect_validation(
        load_mutated("factions.data", |v| {
            v["campaigns"][0]["missions"][0]["map_id"] = json!("CAMPAIGN_USA");
        }),
        "unknown map_id",
    )?;
    expect_validation(
        load_mutated("audio_events.data", |v| {
            if let Some(side) = v["eva"]["ALLYUNDERATTACK"]["side_sounds"].as_object_mut()
                && let Some(names) = side.remove("America")
            {
                side.insert("Bogus".to_string(), names);
            }
        }),
        "unknown side",
    )?;
    expect_validation(
        load_mutated("cursors.data", |v| {
            v["cursors"][0]["name"] = json!("../evil");
            v["cursors"][0]["frames"] = json!(["cursors/../evil/frame_0.png"]);
        }),
        "non-canonical cursor name",
    )?;
    // Negative water z points are valid signed polygon coordinates.
    let negative_z = load_mutated_map("emerald_crossing", |v| {
        let points = v["water_polygons"][0]["points"]
            .as_array_mut()
            .cloned()
            .unwrap_or_default();
        let mut new_points = Vec::new();
        for mut point in points {
            if let Some(arr) = point.as_array_mut()
                && arr.len() == 3
            {
                arr[2] = json!(-5);
            }
            new_points.push(point);
        }
        v["water_polygons"][0]["points"] = Value::Array(new_points);
        v["water_polygons"][0]["surface_z"] = json!("-5");
    });
    if negative_z.is_err() {
        return Err(format!(
            "negative water z polygon rejected: {:?}",
            negative_z.err()
        ));
    }
    Ok(())
}

#[test]
fn negative_round2_envelope_power_campaign_and_map_coverage() -> Result<(), String> {
    // Unknown fields in the adjacently-tagged upgrade effect envelope must fail closed.
    let extra_effect = load_mutated("upgrades.data", |v| {
        v["upgrades"]["Upgrade_CoalitionRadar"]["effect"]["extra"] = json!(1);
    });
    match extra_effect {
        Err(DataError::InvalidJson { file, .. }) if file == "upgrades.data" => {}
        other => {
            return Err(format!(
                "upgrade effect extra field not rejected: {other:?}"
            ));
        }
    }
    // Removed effect field is rejected by serde.
    let mut files = fixture_bytes();
    mutate_json(&mut files, "upgrades.data", |v| {
        if let Some(obj) = v["upgrades"]["Upgrade_Fanaticism"].as_object_mut() {
            obj.remove("effect");
        }
    })?;
    match load_database_from_bytes(&files) {
        Err(DataError::InvalidJson { file, .. }) if file == "upgrades.data" => {}
        other => return Err(format!("removed upgrade effect not rejected: {other:?}")),
    }
    // Cursor names differing only by ASCII case collide on the same asset paths.
    expect_validation(
        load_mutated("cursors.data", |v| {
            if let Some(cursors) = v["cursors"].as_array_mut() {
                for cursor in cursors.iter_mut() {
                    if cursor["name"] == json!("Arrow") {
                        cursor["name"] = json!("normal");
                        cursor["frames"] = json!(["cursors/normal/frame_0.png"]);
                    }
                }
            }
        }),
        "duplicate cursor name",
    )?;
    // Power radius footprint / pulse divisibility invariants.
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_InsurgentRepair"]["radius"] = json!("999");
        }),
        "repair_zone radius must equal cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_InsurgentRepair"]["power_params"]["duration_ticks"] = json!(151);
        }),
        "divisible by pulse_interval_ticks",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_InsurgentRepair"]["power_params"]["heal_per_pulse"] = json!(30);
        }),
        "repair_zone total heal",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_InsurgentRepair"]["power_params"]["duration_ticks"] = json!(600);
        }),
        "repair_zone total heal",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_SyndicateMines"]["power_params"]["truthful_desc"] =
                json!("no numeric hint here");
        }),
        "missing mine_count",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_RocketBarrage"]["power_params"]["spread_radius"] = json!("200");
        }),
        "spread+splash exceeds cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_CoalitionAirstrike"]["power_params"]["damage_radius"] = json!("100");
        }),
        "extent+radius+spacing exceeds cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_OrbitalBeam"]["power_params"]["sweep_half_extent"] = json!("100");
        }),
        "beam max sweep reach exceeds cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_CoalitionRecon"]["power_params"]["reveal_radius"] = json!("150");
        }),
        "reveal_radius must equal cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_SyndicateEMP"]["power_params"]["effect_radius"] = json!("150");
        }),
        "effect_radius must equal cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_SyndicateMines"]["power_params"]["blast_radius"] = json!("100");
        }),
        "max_mine_site_radius+blast_radius exceeds cursor radius",
    )?;
    expect_validation(
        load_mutated("powers.data", |v| {
            v["powers"]["SP_BallisticMissile"]["power_params"]["blast_rings"][0]["outer_radius"] =
                json!("200");
        }),
        "blast outer_radius exceeds cursor radius",
    )?;
    // Duplicate campaign mission map ids are rejected case-insensitively.
    expect_validation(
        load_mutated("factions.data", |v| {
            v["campaigns"][1]["missions"][0]["map_id"] = json!("Campaign_USA");
        }),
        "duplicate campaign mission map_id",
    )?;
    // Weapons must have non-empty resolvable fire/detonation FX.
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["fire_fx"] = json!("");
        }),
        "empty or unknown fire_fx",
    )?;
    expect_validation(
        load_mutated("weapons.data", |v| {
            v["weapons"]["Wep_CoalitionCannon"]["detonation_fx"] = json!("");
        }),
        "empty or unknown detonation_fx",
    )?;
    // Map string NUL and trademark validation.
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["objects"][0]["owner"] = json!("\u{0}");
        }),
        "invalid owner",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["water_polygons"][0]["layer_name"] = json!("bad\u{0}layer");
        }),
        "embedded NUL in layer_name",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["objects"][0]["properties"] = json!({"note": "Generals"});
        }),
        "forbidden trademark text",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["world_name"] = json!("Command & Conquer");
        }),
        "forbidden trademark text",
    )?;
    Ok(())
}

#[test]
fn star_graph_waypoint_links_validate() -> Result<(), String> {
    let result = load_mutated_map("emerald_crossing", |v| {
        let max_id = v["waypoints"]
            .as_array()
            .and_then(|arr| arr.iter().filter_map(|w| w["id"].as_i64()).max())
            .unwrap_or(0);
        let leaf_count = 1000_i64;
        let center_id = v["waypoints"][0]["id"].as_i64().unwrap_or(1);
        let leaf_ids: Vec<i64> = (1..=leaf_count).map(|i| max_id + i).collect();
        if let Some(waypoints) = v["waypoints"].as_array_mut() {
            let mut center_links = leaf_ids.clone();
            center_links.sort_unstable();
            waypoints[0]["links"] = json!(center_links);
            for (idx, leaf_id) in leaf_ids.iter().enumerate() {
                waypoints.push(json!({
                    "bi_directional": true,
                    "id": leaf_id,
                    "links": [center_id],
                    "name": format!("StarLeaf{idx:04}"),
                    "path_labels": [],
                    "x": "0",
                    "y": "0",
                    "z": "0"
                }));
            }
        }
    });
    if let Err(err) = result {
        return Err(format!("valid star-graph waypoint map rejected: {err:?}"));
    }
    Ok(())
}

#[test]
fn negative_map_and_manifest_validation() -> Result<(), String> {
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            if let Some(heights) = v["heights"].as_array_mut() {
                heights.pop();
            }
        }),
        "heights length",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["objects"][0]["template"] = json!("UnknownTemplate");
        }),
        "unknown object template",
    )?;
    expect_validation(
        load_mutated("maps_manifest.data", |v| {
            v["maps"][0]["data_sha256"] = json!("not-a-hash");
        }),
        "sha256",
    )?;
    expect_validation(
        load_mutated("maps_manifest.data", |v| {
            v["maps"][0]["data_sha256"] = json!("0".repeat(64));
        }),
        "data_sha256 mismatch",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["id"] = json!("wrong_id");
        }),
        "non-canonical map id",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["waypoints"][0]["x"] = json!("1.0");
        }),
        "non-canonical",
    )?;
    let asymmetric = load_mutated("maps/emerald_crossing.data", |v| {
        let waypoints = v["waypoints"].as_array_mut();
        if let Some(waypoints) = waypoints {
            for wp in waypoints.iter_mut() {
                if wp["links"]
                    .as_array()
                    .is_some_and(|links| !links.is_empty())
                {
                    wp["links"] = json!([]);
                    break;
                }
            }
        }
    });
    expect_validation(asymmetric, "asymmetric waypoint link")?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["schema_version"] = json!(2);
        }),
        "schema_version",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["tile_class_index"][0] = json!(3);
        }),
        "tile_class_index",
    )?;
    expect_validation(
        load_mutated("maps/emerald_crossing.data", |v| {
            v["water_polygons"][0]["surface_z"] = json!("25");
        }),
        "surface_z",
    )?;
    Ok(())
}
