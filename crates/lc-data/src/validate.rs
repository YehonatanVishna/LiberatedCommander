// SPDX-License-Identifier: GPL-3.0-or-later
//! Cross-reference and semantic validation for a loaded `GameDatabase`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};

use crate::database::{DataError, EXPECTED_MAP_IDS, GameDatabase};
use crate::maps::{
    LightSpecDef, MapData, MapLightSetDef, MapObjectDef, PerimeterTriggerDef, WaterPolygonDef,
};
use crate::media::{MapManifestEntry, MappedImageDef};
use crate::tables::{
    CohesionAuraParams, DamageTypeBonusParams, DamageTypeResistParams, EmpMinesDeployParams,
    ObjectTemplateDef, OutOfCombatRegenParams, PowerParams, UpgradeEffect,
    WorkerSpeedAndCapacityParams,
};

const MAX_COORD_ABS: i64 = 1_000_000;
const MAX_LIGHT_ABS: i64 = 100;
const MAX_MAP_DIM: i64 = 512;
const MAX_MAP_CELLS: i64 = MAX_MAP_DIM * MAX_MAP_DIM;
const MAX_INT32: i64 = 2_147_483_647;
const MAP_SCALE_1E6: i64 = 1_000_000;
const PLAIN_SCALE_1E12: i64 = 1_000_000_000_000;

const EXPECTED_MAP_NAMES: [(&str, &str); 9] = [
    ("campaign_china", "Campaign_China"),
    ("campaign_gla", "Campaign_GLA"),
    ("campaign_usa", "Campaign_USA"),
    ("dustbowl_valley", "Dustbowl_Valley"),
    ("emerald_crossing", "Emerald_Crossing"),
    ("frostline_ridge", "Frostline_Ridge"),
    ("iron_metropolis", "Iron_Metropolis"),
    ("shellmapliberatedcommander", "ShellMapLiberatedCommander"),
    ("six_peaks_basin", "Six_Peaks_Basin"),
];

const TERRAIN_TEXTURES: [(&str, &str); 6] = [
    ("DesertRock_01", "terrain/terrain_desert_rock.png"),
    ("DesertSand_01", "terrain/terrain_desert_sand.png"),
    ("Dirt_01", "terrain/terrain_dirt.png"),
    ("Grass_01", "terrain/terrain_grass.png"),
    ("Snow_01", "terrain/terrain_snow.png"),
    ("UrbanAsphalt_01", "terrain/terrain_urban_asphalt.png"),
];

const TECH_TEMPLATES: [&str; 3] = ["TechHospital", "TechOilDerrick", "TechArtilleryPlatform"];
const SUPPLY_TEMPLATE: &str = "SupplyDock";

pub fn validate_database(db: &GameDatabase) -> Result<(), DataError> {
    validate_database_internal(db, true)
}

pub(crate) fn validate_database_internal(
    db: &GameDatabase,
    scan_all_strings: bool,
) -> Result<(), DataError> {
    let mut errors = Vec::new();
    if scan_all_strings {
        match serde_json::to_value(db) {
            Ok(value) => scan_raw_json_strings(&value, "database", &mut errors),
            Err(err) => errors.push(format!(
                "failed to serialize database for string scan: {err}"
            )),
        }
    }
    check_schema_versions(db, &mut errors);
    check_counts(db, &mut errors);
    let mapped_names = check_mapped_images(db, &mut errors);
    check_cursors(db, &mut errors);
    check_audio(db, &mut errors);
    check_strings(db, &mut errors);
    check_armor(db, &mut errors);
    check_locomotors(db, &mut errors);
    check_objects(db, &mut errors);
    check_weapons(db, &mut errors);
    check_fx_and_ocl(db, &mut errors);
    check_commands(db, &mut errors, &mapped_names);
    check_upgrades(db, &mut errors, &mapped_names);
    check_sciences(db, &mut errors, &mapped_names);
    check_powers(db, &mut errors, &mapped_names);
    check_factions(db, &mut errors, &mapped_names);
    check_ai_profiles(db, &mut errors);
    check_gamedata(db, &mut errors);
    check_input_defaults(db, &mut errors);
    check_maps(db, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(DataError::Validation(errors))
    }
}

// ---------------------------------------------------------------------------
// Canonical decimal / path helpers
// ---------------------------------------------------------------------------

/// Parses a decimal string with no exponent and up to 12 integer/fraction digits
/// (accepts trailing fractional zeros emitted by `data_tables` spec literals).
/// Returns the exact value scaled by 1e12.
fn parse_plain_decimal_scaled(raw: &str) -> Option<i128> {
    if raw.is_empty() || raw.len() > 40 || !raw.is_ascii() {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut idx = 0_usize;
    let negative = bytes.first() == Some(&b'-');
    if negative {
        idx = 1;
    }
    let int_start = idx;
    match bytes.get(idx)? {
        b'0' => {
            idx += 1;
            if matches!(bytes.get(idx), Some(b'0'..=b'9')) {
                return None;
            }
        }
        b'1'..=b'9' => {
            idx += 1;
            while matches!(bytes.get(idx), Some(b'0'..=b'9')) {
                idx += 1;
                if idx - int_start > 12 {
                    return None;
                }
            }
        }
        _ => return None,
    }
    let int_part = raw.get(int_start..idx)?;
    let mut frac_scaled: i128 = 0;
    let mut frac_scale: i128 = 100_000_000_000;
    if bytes.get(idx) == Some(&b'.') {
        idx += 1;
        let frac_start = idx;
        while matches!(bytes.get(idx), Some(b'0'..=b'9')) {
            let frac_len = idx - frac_start;
            if frac_len >= 12 {
                return None;
            }
            let digit = i128::from(bytes.get(idx).copied()? - b'0');
            frac_scaled += digit * frac_scale;
            frac_scale /= 10;
            idx += 1;
        }
        if idx == frac_start {
            return None;
        }
    }
    if idx != bytes.len() {
        return None;
    }
    let int_value = int_part.parse::<i128>().ok()?;
    let magnitude = int_value
        .checked_mul(i128::from(PLAIN_SCALE_1E12))?
        .checked_add(frac_scaled)?;
    if negative && magnitude == 0 {
        return None;
    }
    Some(if negative { -magnitude } else { magnitude })
}

/// Parses the strict map-coordinate grammar `-?(0|[1-9][0-9]{0,8})(\.[0-9]{0,5}[1-9])?`.
fn parse_strict_map_decimal_scaled(raw: &str, max_abs_scaled: i64) -> Option<i64> {
    if raw.is_empty() || raw.len() > 40 || !raw.is_ascii() {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut idx = 0_usize;
    let negative = bytes.first() == Some(&b'-');
    if negative {
        idx = 1;
    }
    let int_start = idx;
    match bytes.get(idx)? {
        b'0' => {
            idx += 1;
            if matches!(bytes.get(idx), Some(b'0'..=b'9')) {
                return None;
            }
        }
        b'1'..=b'9' => {
            idx += 1;
            while matches!(bytes.get(idx), Some(b'0'..=b'9')) {
                idx += 1;
                if idx - int_start > 9 {
                    return None;
                }
            }
        }
        _ => return None,
    }
    let int_part = raw.get(int_start..idx)?;
    let mut frac_scaled: i64 = 0;
    let mut frac_scale: i64 = 100_000;
    if bytes.get(idx) == Some(&b'.') {
        idx += 1;
        let frac_start = idx;
        while matches!(bytes.get(idx), Some(b'0'..=b'9')) {
            if idx - frac_start >= 6 {
                return None;
            }
            let digit = i64::from(bytes.get(idx).copied()? - b'0');
            frac_scaled += digit * frac_scale;
            frac_scale /= 10;
            idx += 1;
        }
        if idx == frac_start || bytes.get(idx - 1) == Some(&b'0') {
            return None;
        }
    }
    if idx != bytes.len() {
        return None;
    }
    let int_value = int_part.parse::<i64>().ok()?;
    let magnitude = int_value
        .checked_mul(MAP_SCALE_1E6)?
        .checked_add(frac_scaled)?;
    if negative && magnitude == 0 {
        return None;
    }
    let value = if negative { -magnitude } else { magnitude };
    if value < -max_abs_scaled || value > max_abs_scaled {
        return None;
    }
    Some(value)
}

fn canonical_decimal(raw: &str, ctx: &str, errors: &mut Vec<String>) -> Option<i128> {
    let scaled = parse_plain_decimal_scaled(raw);
    if scaled.is_none() {
        errors.push(format!("{ctx}: non-canonical decimal {raw:?}"));
    }
    scaled
}

fn strict_map_decimal(raw: &str, max_abs: i64, ctx: &str, errors: &mut Vec<String>) -> Option<i64> {
    let scaled = parse_strict_map_decimal_scaled(raw, max_abs.saturating_mul(MAP_SCALE_1E6));
    if scaled.is_none() {
        errors.push(format!(
            "{ctx}: non-canonical or out-of-range decimal {raw:?}"
        ));
    }
    scaled
}

fn canonical_nonneg(raw: &str, ctx: &str, errors: &mut Vec<String>) -> Option<i128> {
    let value = canonical_decimal(raw, ctx, errors)?;
    if value < 0 {
        errors.push(format!("{ctx}: negative decimal {raw:?}"));
        return None;
    }
    Some(value)
}

fn canonical_positive(raw: &str, ctx: &str, errors: &mut Vec<String>) -> Option<i128> {
    let value = canonical_nonneg(raw, ctx, errors)?;
    if value <= 0 {
        errors.push(format!("{ctx}: expected positive decimal, got {raw:?}"));
        return None;
    }
    Some(value)
}

fn plain_decimal_value(raw: &str) -> Option<i128> {
    parse_plain_decimal_scaled(raw)
}

fn desc_contains_number(desc: &str, value: i64) -> bool {
    desc.contains(&value.to_string())
}

fn ceil_ticks_ms(ms: i64) -> Option<i64> {
    if ms < 0 {
        return None;
    }
    let numerator = ms.checked_mul(30)?.checked_add(999)?;
    Some(numerator / 1000)
}

fn ceil_ticks_seconds_decimal(scaled_seconds: i128) -> Option<i64> {
    if scaled_seconds < 0 {
        return None;
    }
    let scale = i128::from(PLAIN_SCALE_1E12);
    let numerator = scaled_seconds.checked_mul(30)?.checked_add(scale - 1)?;
    let ticks = numerator / scale;
    i64::try_from(ticks).ok()
}

fn is_reserved_stem(stem: &str) -> bool {
    matches!(
        stem,
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

fn is_canonical_stem(stem: &str) -> bool {
    let mut bytes = stem.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    if !bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') {
        return false;
    }
    !is_reserved_stem(stem)
}

fn strip_canonical_suffix<'a>(raw: &'a str, suffix: &str) -> Option<&'a str> {
    let stem = raw.strip_suffix(suffix)?;
    if is_canonical_stem(stem) {
        Some(stem)
    } else {
        None
    }
}

fn is_texture_png(raw: &str) -> bool {
    raw.strip_prefix("textures/")
        .and_then(|rest| strip_canonical_suffix(rest, ".png"))
        .is_some()
}

fn audio_sound_stem(path: &str, allowed_buckets: &[&str]) -> Option<String> {
    let rest = path.strip_prefix("audio/")?;
    let (bucket, filename) = rest.split_once('/')?;
    if !allowed_buckets.contains(&bucket) {
        return None;
    }
    let stem = strip_canonical_suffix(filename, ".wav")?;
    let expected_bucket = if stem.starts_with("vo_") {
        "voices"
    } else {
        "sfx"
    };
    if bucket != expected_bucket {
        return None;
    }
    Some(stem.to_string())
}

fn is_lower_hex64(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_valid_plain_map_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && !is_reserved_stem(&raw.to_ascii_lowercase())
}

fn contains_nul(raw: &str) -> bool {
    raw.as_bytes().contains(&0)
}

fn is_trademark_sep(byte: u8) -> bool {
    byte.is_ascii_whitespace() || matches!(byte, b'_' | b'.' | b'-')
}

fn skip_trademark_seps(bytes: &[u8], mut idx: usize) -> usize {
    while idx < bytes.len() && is_trademark_sep(bytes[idx]) {
        idx += 1;
    }
    idx
}

fn starts_at(bytes: &[u8], idx: usize, pattern: &[u8]) -> bool {
    bytes.get(idx..idx.saturating_add(pattern.len())) == Some(pattern)
}

fn has_forbidden_trademark(raw: &str) -> bool {
    let mut normalized = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\u{017f}' => normalized.push('s'),
            '\u{212a}' => normalized.push('k'),
            '\u{0130}' | '\u{0131}' => normalized.push('i'),
            '\u{001c}'..='\u{001f}' => normalized.push(' '),
            c if c.is_whitespace() => normalized.push(' '),
            c => normalized.push(c.to_ascii_lowercase()),
        }
    }
    let bytes = normalized.as_bytes();
    for idx in 0..bytes.len() {
        let before_letter = idx == 0 || !bytes[idx - 1].is_ascii_lowercase();
        let before_alnum =
            idx == 0 || !(bytes[idx - 1].is_ascii_lowercase() || bytes[idx - 1].is_ascii_digit());
        if starts_at(bytes, idx, b"generals") {
            let after = idx + 8 >= bytes.len() || !bytes[idx + 8].is_ascii_lowercase();
            if before_letter && after {
                return true;
            }
        }
        if starts_at(bytes, idx, b"command") {
            let mid = skip_trademark_seps(bytes, idx + 7);
            let after_mid = if starts_at(bytes, mid, b"&") {
                Some(mid + 1)
            } else if starts_at(bytes, mid, b"and") {
                Some(mid + 3)
            } else {
                None
            };
            if let Some(next_idx) = after_mid {
                let suffix = skip_trademark_seps(bytes, next_idx);
                if starts_at(bytes, suffix, b"conquer") {
                    return true;
                }
            }
        }
        if bytes[idx] == b'c' && before_alnum {
            let amp = skip_trademark_seps(bytes, idx + 1);
            if amp < bytes.len() && bytes[amp] == b'&' {
                let last = skip_trademark_seps(bytes, amp + 1);
                if last < bytes.len()
                    && bytes[last] == b'c'
                    && (last + 1 >= bytes.len()
                        || !bytes[last + 1].is_ascii_lowercase()
                        || starts_at(bytes, last + 1, b"generals"))
                {
                    return true;
                }
            }
        }
        if starts_at(bytes, idx, b"zero") {
            let next_idx = skip_trademark_seps(bytes, idx + 4);
            if starts_at(bytes, next_idx, b"hour") {
                return true;
            }
        }
        if starts_at(bytes, idx, b"electronic") {
            let next_idx = skip_trademark_seps(bytes, idx + 10);
            if starts_at(bytes, next_idx, b"arts") {
                return true;
            }
        }
        if starts_at(bytes, idx, b"ea") && before_letter {
            let next_idx = skip_trademark_seps(bytes, idx + 2);
            if starts_at(bytes, next_idx, b"games")
                && (next_idx + 5 >= bytes.len() || !bytes[next_idx + 5].is_ascii_lowercase())
            {
                return true;
            }
        }
    }
    false
}

fn check_trademark_text(raw: &str, ctx: &str, errors: &mut Vec<String>) {
    if has_forbidden_trademark(raw) {
        errors.push(format!("{ctx}: forbidden trademark text {raw:?}"));
    }
}

fn scan_raw_text(text: &str, ctx: &str, errors: &mut Vec<String>) {
    if contains_nul(text) {
        errors.push(format!("{ctx}: embedded NUL byte"));
    }
    check_trademark_text(text, ctx, errors);
}

struct StringScanSeed<'a> {
    errors: &'a mut Vec<String>,
    ctx: &'a str,
}

impl<'de> DeserializeSeed<'de> for StringScanSeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<(), D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(StringScanVisitor {
            errors: self.errors,
            ctx: self.ctx,
        })
    }
}

struct StringScanVisitor<'a> {
    errors: &'a mut Vec<String>,
    ctx: &'a str,
}

impl<'de> Visitor<'de> for StringScanVisitor<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("any JSON value")
    }

    fn visit_bool<E>(self, _value: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E>(self, _value: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E>(self, _value: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E>(self, _value: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_none<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E>(self, value: &str) -> Result<(), E> {
        scan_raw_text(value, self.ctx, self.errors);
        Ok(())
    }

    fn visit_string<E>(self, value: String) -> Result<(), E> {
        scan_raw_text(&value, self.ctx, self.errors);
        Ok(())
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<(), A::Error>
    where
        A: SeqAccess<'de>,
    {
        let ctx = self.ctx;
        let errors = self.errors;
        while seq
            .next_element_seed(StringScanSeed {
                errors: &mut *errors,
                ctx,
            })?
            .is_some()
        {}
        Ok(())
    }

    fn visit_map<A>(self, mut map: A) -> Result<(), A::Error>
    where
        A: MapAccess<'de>,
    {
        let ctx = self.ctx;
        let errors = self.errors;
        while let Some(key) = map.next_key::<String>()? {
            scan_raw_text(&key, ctx, errors);
            map.next_value_seed(StringScanSeed {
                errors: &mut *errors,
                ctx,
            })?;
        }
        Ok(())
    }
}

/// Streaming raw JSON string scan: visits every occurrence (including duplicate
/// object keys) before any map deduplication can hide malicious values.
pub(crate) fn scan_raw_json_bytes(
    bytes: &[u8],
    file: &str,
    errors: &mut Vec<String>,
) -> Result<(), DataError> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    StringScanSeed { errors, ctx: file }
        .deserialize(&mut deserializer)
        .map_err(|err| DataError::InvalidJson {
            file: file.to_string(),
            message: err.to_string(),
        })?;
    deserializer.end().map_err(|err| DataError::InvalidJson {
        file: file.to_string(),
        message: err.to_string(),
    })
}

/// Recursively scans a structured JSON value for embedded NUL bytes and
/// forbidden trademark tokens (used by direct `validate_database` calls on an
/// in-memory mutated database).
pub(crate) fn scan_raw_json_strings(
    value: &serde_json::Value,
    file: &str,
    errors: &mut Vec<String>,
) {
    match value {
        serde_json::Value::String(text) => scan_raw_text(text, file, errors),
        serde_json::Value::Array(items) => {
            for item in items {
                scan_raw_json_strings(item, file, errors);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                scan_raw_text(key, file, errors);
                scan_raw_json_strings(item, file, errors);
            }
        }
        _ => {}
    }
}

fn canonical_mods(mods: &str) -> String {
    let mut tokens: Vec<String> = mods
        .split('+')
        .map(|tok| tok.trim().to_ascii_uppercase())
        .filter(|tok| !tok.is_empty())
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens.join("+")
}

fn check_key_exists(db: &GameDatabase, key: &str, ctx: &str, errors: &mut Vec<String>) {
    if !db.strings.strings.contains_key(key) {
        errors.push(format!("{ctx}: missing string key {key:?}"));
    }
}

// ---------------------------------------------------------------------------
// Schema versions & counts
// ---------------------------------------------------------------------------

fn check_schema_versions(db: &GameDatabase, errors: &mut Vec<String>) {
    let checks: [(&str, u32); 16] = [
        ("ai_profiles.data", db.ai_profiles.schema_version),
        ("armor.data", db.armors.schema_version),
        ("audio_events.data", db.audio_events.schema_version),
        ("commands.data", db.commands.schema_version),
        ("cursors.data", db.cursors.schema_version),
        ("factions.data", db.factions.schema_version),
        ("fx.data", db.fx.schema_version),
        ("gamedata.data", db.gamedata.schema_version),
        ("input_defaults.data", db.input_defaults.schema_version),
        ("locomotors.data", db.locomotors.schema_version),
        ("maps_manifest.data", db.maps_manifest.schema_version),
        ("objects.data", db.objects.schema_version),
        ("ocl.data", db.ocl.schema_version),
        ("powers.data", db.powers.schema_version),
        ("sciences.data", db.sciences.schema_version),
        ("strings_en.data", db.strings.schema_version),
    ];
    for (file, version) in checks {
        if version != 1 {
            errors.push(format!("{file}: unsupported schema_version {version}"));
        }
    }
    if db.upgrades.schema_version != 1 {
        errors.push(format!(
            "upgrades.data: unsupported schema_version {}",
            db.upgrades.schema_version
        ));
    }
    if db.weapons.schema_version != 1 {
        errors.push(format!(
            "weapons.data: unsupported schema_version {}",
            db.weapons.schema_version
        ));
    }
    for (id, map) in &db.maps {
        if map.schema_version != 1 {
            errors.push(format!(
                "maps/{id}.data: unsupported schema_version {}",
                map.schema_version
            ));
        }
    }
    if db.strings.locale != "en" {
        errors.push(format!(
            "strings_en.data: locale must be 'en', got {:?}",
            db.strings.locale
        ));
    }
}

fn check_counts(db: &GameDatabase, errors: &mut Vec<String>) {
    let expected: [(&str, usize, usize); 22] = [
        ("factions", db.factions.factions.len(), 3),
        (
            "multiplayer_colors",
            db.factions.multiplayer_colors.len(),
            8,
        ),
        (
            "starting_money_choices",
            db.factions.starting_money_choices.len(),
            4,
        ),
        ("campaigns", db.factions.campaigns.len(), 3),
        ("objects", db.objects.objects.len(), 92),
        ("weapons", db.weapons.weapons.len(), 35),
        ("armors", db.armors.armors.len(), 10),
        ("damage_types", db.armors.damage_types.len(), 9),
        ("locomotors", db.locomotors.locomotors.len(), 7),
        ("upgrades", db.upgrades.upgrades.len(), 14),
        ("sciences", db.sciences.sciences.len(), 12),
        ("powers", db.powers.powers.len(), 11),
        ("ocls", db.ocl.ocls.len(), 4),
        ("fx_lists", db.fx.fx_lists.len(), 12),
        ("particle_systems", db.fx.particle_systems.len(), 19),
        ("mapped_images", db.mapped_images.len(), 200),
        ("cursors", db.cursors.cursors.len(), 48),
        (
            "audio sound_effects",
            db.audio_events.sound_effects.len(),
            111,
        ),
        ("audio speech", db.audio_events.speech.len(), 28),
        ("audio eva", db.audio_events.eva.len(), 53),
        ("audio music", db.audio_events.music.len(), 10),
        ("maps_manifest maps", db.maps_manifest.maps.len(), 9),
    ];
    for (label, actual, wanted) in expected {
        if actual != wanted {
            errors.push(format!(
                "count mismatch for {label}: expected {wanted}, got {actual}"
            ));
        }
    }
    let grantable = db
        .sciences
        .sciences
        .values()
        .filter(|science| science.is_grantable)
        .count();
    if grantable != 9 {
        errors.push(format!(
            "count mismatch for grantable sciences: expected 9, got {grantable}"
        ));
    }
    if db.commands.max_slots != 18 {
        errors.push(format!(
            "commands.data.max_slots: expected 18, got {}",
            db.commands.max_slots
        ));
    }
    if db.maps.len() != 9 {
        errors.push(format!("expected 9 loaded maps, got {}", db.maps.len()));
    }
}

// ---------------------------------------------------------------------------
// Strings, audio, cursors, mapped images
// ---------------------------------------------------------------------------

fn check_strings(db: &GameDatabase, errors: &mut Vec<String>) {
    if db
        .strings
        .strings
        .contains_key("GUI:Command&ConquerGenerals")
    {
        errors.push("strings_en.data: legacy forbidden key must be omitted".to_string());
    }
    let keys: BTreeSet<&str> = db.strings.strings.keys().map(String::as_str).collect();
    let mut key_count = 0_usize;
    for key in keys {
        if key.is_empty() {
            errors.push("strings_en.data: empty string key".to_string());
        }
        key_count += 1;
    }
    if key_count < 1200 {
        errors.push(format!(
            "strings_en.data: unexpectedly few string keys ({key_count})"
        ));
    }
    for (key, value) in &db.strings.strings {
        if key != key.trim() {
            errors.push(format!("strings_en.data: whitespace-padded key {key:?}"));
        }
        let _ = value;
    }
}

fn check_mapped_images(db: &GameDatabase, errors: &mut Vec<String>) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut seen_lower = BTreeSet::new();
    for (idx, image) in db.mapped_images.iter().enumerate() {
        let ctx = format!("mapped_images[{idx}]");
        check_mapped_image(image, &ctx, errors);
        if names.contains(&image.name) || !seen_lower.insert(image.name.to_ascii_lowercase()) {
            errors.push(format!(
                "{ctx}: duplicate mapped image name {:?}",
                image.name
            ));
        }
        names.insert(image.name.clone());
    }
    names
}

fn check_mapped_image(image: &MappedImageDef, ctx: &str, errors: &mut Vec<String>) {
    if image.name.is_empty() || !image.name.is_ascii() || contains_nul(&image.name) {
        errors.push(format!("{ctx}: invalid name {:?}", image.name));
    }
    if image.status != "NONE" {
        errors.push(format!("{ctx}: invalid status {:?}", image.status));
    }
    if image.texture_width <= 0 || image.texture_height <= 0 {
        errors.push(format!("{ctx}: non-positive texture dimensions"));
    }
    if !(image.left >= 0
        && image.top >= 0
        && image.left < image.right
        && image.right <= image.texture_width
        && image.top < image.bottom
        && image.bottom <= image.texture_height)
    {
        errors.push(format!(
            "{ctx}: rect ({},{})-({},{}) out of bounds {}x{}",
            image.left,
            image.top,
            image.right,
            image.bottom,
            image.texture_width,
            image.texture_height
        ));
    }
    if image.width <= 0
        || image.height <= 0
        || image.right.checked_sub(image.left) != Some(image.width)
        || image.bottom.checked_sub(image.top) != Some(image.height)
    {
        errors.push(format!("{ctx}: rect size mismatch"));
    }
    if !is_texture_png(&image.texture) {
        errors.push(format!("{ctx}: non-canonical texture {:?}", image.texture));
    }
    if !image.texture_source.ends_with(".tga")
        || image.texture_source.len() <= 4
        || image.texture_source.contains('/')
        || image.texture_source.contains('\\')
        || !image.texture_source.is_ascii()
        || contains_nul(&image.texture_source)
    {
        errors.push(format!(
            "{ctx}: invalid texture_source {:?}",
            image.texture_source
        ));
    }
}

fn check_cursors(db: &GameDatabase, errors: &mut Vec<String>) {
    let mut names = BTreeSet::new();
    let mut seen_lower = BTreeSet::new();
    if db.cursors.cursors.is_empty() {
        errors.push("cursors.data: no cursors".to_string());
    }
    for (idx, cursor) in db.cursors.cursors.iter().enumerate() {
        let ctx = format!("cursor[{}] {:?}", idx, cursor.name);
        let lower = cursor.name.to_ascii_lowercase();
        if cursor.name.is_empty() || !cursor.name.is_ascii() || !is_canonical_stem(&lower) {
            errors.push(format!("{ctx}: invalid or non-canonical cursor name"));
        }
        if !names.insert(cursor.name.clone()) || !seen_lower.insert(lower.clone()) {
            errors.push(format!("{ctx}: duplicate cursor name"));
        }
        if cursor.width <= 0 || cursor.height <= 0 {
            errors.push(format!("{ctx}: non-positive dimensions"));
        }
        if cursor.hotspot_x < 0
            || cursor.hotspot_x >= cursor.width
            || cursor.hotspot_y < 0
            || cursor.hotspot_y >= cursor.height
        {
            errors.push(format!("{ctx}: hotspot out of bounds"));
        }
        if cursor.frames.is_empty() {
            errors.push(format!("{ctx}: cursor has no frames"));
        }
        for (frame_idx, frame) in cursor.frames.iter().enumerate() {
            let expected = format!("cursors/{lower}/frame_{frame_idx}.png");
            if *frame != expected {
                errors.push(format!(
                    "{ctx}: frame path {frame:?} != expected {expected:?}"
                ));
            }
        }
        if cursor.default_frame < 0
            || usize::try_from(cursor.default_frame)
                .ok()
                .is_none_or(|v| v >= cursor.frames.len())
        {
            errors.push(format!("{ctx}: default_frame out of range"));
        }
        if cursor.sequence.is_empty() {
            errors.push(format!("{ctx}: empty sequence"));
        }
        if cursor.sequence.len() != cursor.step_jiffies.len() {
            errors.push(format!("{ctx}: step_jiffies length mismatch"));
        }
        for seq in &cursor.sequence {
            if *seq < 0
                || usize::try_from(*seq)
                    .ok()
                    .is_none_or(|v| v >= cursor.frames.len())
            {
                errors.push(format!("{ctx}: sequence index {seq} out of range"));
            }
        }
        if cursor.step_jiffies.iter().any(|j| *j <= 0) {
            errors.push(format!("{ctx}: step_jiffies must be positive"));
        }
        if cursor.jiffies <= 0 {
            errors.push(format!("{ctx}: jiffies must be positive"));
        }
        if !cursor.fps.is_finite() || cursor.fps <= 0.0 {
            errors.push(format!("{ctx}: fps must be finite and positive"));
        }
    }
    if !names.contains(&db.cursors.default_cursor) {
        errors.push(format!(
            "cursors.data: default_cursor {:?} missing",
            db.cursors.default_cursor
        ));
    }
}

fn check_audio(db: &GameDatabase, errors: &mut Vec<String>) {
    check_audio_settings(db, errors);
    for (name, sfx) in &db.audio_events.sound_effects {
        let ctx = format!("sound_effects[{name:?}]");
        if sfx.files.len() != sfx.sounds.len() || sfx.sounds.is_empty() {
            errors.push(format!("{ctx}: files/sounds count mismatch or empty"));
        }
        for (idx, (file, stem)) in sfx.files.iter().zip(sfx.sounds.iter()).enumerate() {
            if audio_sound_stem(file, &["sfx", "voices"]).as_deref() != Some(stem.as_str()) {
                errors.push(format!("{ctx}: file[{idx}] mismatch {file:?} vs {stem:?}"));
            }
        }
        if sfx.sounds.iter().any(|stem| stem.is_empty()) {
            errors.push(format!("{ctx}: empty sound stem"));
        }
        if sfx.limit < 0
            || sfx.min_volume < 0
            || sfx.volume < 0
            || sfx.min_range < 0
            || sfx.max_range < sfx.min_range
        {
            errors.push(format!("{ctx}: negative or inverted audio bounds"));
        }
        if sfx.types.is_empty() {
            errors.push(format!("{ctx}: empty types"));
        }
        if sfx.priority.is_empty() {
            errors.push(format!("{ctx}: empty priority"));
        }
    }

    let mut speech_keys = BTreeSet::new();
    for (name, speech) in &db.audio_events.speech {
        let ctx = format!("speech[{name:?}]");
        if strip_canonical_suffix(&speech.filename, ".wav").is_none()
            || speech.file != format!("audio/speech/{}", speech.filename)
        {
            errors.push(format!(
                "{ctx}: file {:?} / filename {:?} mismatch",
                speech.file, speech.filename
            ));
        }
        if speech.filename.is_empty() || speech.volume < 0 || speech.types.is_empty() {
            errors.push(format!("{ctx}: invalid speech entry"));
        }
        speech_keys.insert(name.clone());
    }

    for (name, track) in &db.audio_events.music {
        let ctx = format!("music[{name:?}]");
        if strip_canonical_suffix(&track.filename, ".mp3").is_none()
            || track.file != format!("audio/music/{}", track.filename)
        {
            errors.push(format!(
                "{ctx}: file {:?} / filename {:?} mismatch",
                track.file, track.filename
            ));
        }
        if track.volume < 0
            || !matches!(
                track.kind.as_str(),
                "ambient" | "combat" | "credits" | "menu" | "score"
            )
        {
            errors.push(format!("{ctx}: invalid volume or kind {:?}", track.kind));
        }
    }

    for (name, eva) in &db.audio_events.eva {
        let ctx = format!("eva[{name:?}]");
        if eva.expiration_time_ms < 0 || eva.priority < 0 || eva.time_between_checks_ms < 0 {
            errors.push(format!("{ctx}: negative timing/priority"));
        }
        if eva.side_sounds.is_empty() {
            errors.push(format!("{ctx}: missing side_sounds"));
        }
        for (side, sounds) in &eva.side_sounds {
            if !matches!(side.as_str(), "America" | "China" | "GLA") {
                errors.push(format!("{ctx}: unknown side {side:?}"));
            }
            if sounds.is_empty() {
                errors.push(format!("{ctx}: empty sounds for {side:?}"));
            }
            for sound in sounds {
                if !speech_keys.contains(sound) {
                    errors.push(format!(
                        "{ctx}: side {side:?} references missing speech {sound:?}"
                    ));
                }
            }
        }
    }

    for (name, event) in &db.audio_events.misc_audio {
        if !db.audio_events.sound_effects.contains_key(event.as_str()) {
            errors.push(format!(
                "misc_audio[{name:?}]: missing audio event {event:?}"
            ));
        }
    }

    for (weapon_name, weapon) in &db.weapons.weapons {
        if !db
            .audio_events
            .sound_effects
            .contains_key(weapon.fire_sound.as_str())
        {
            errors.push(format!(
                "weapon {weapon_name:?}: missing fire_sound {:?}",
                weapon.fire_sound
            ));
        }
    }
    for (fx_name, fx) in &db.fx.fx_lists {
        for sound in &fx.sounds {
            if !db.audio_events.sound_effects.contains_key(sound.as_str()) {
                errors.push(format!("fx {fx_name:?}: missing sound {sound:?}"));
            }
        }
    }
    for (obj_name, obj) in &db.objects.objects {
        for (label, voice) in [
            ("voice_attack", &obj.voice_attack),
            ("voice_move", &obj.voice_move),
            ("voice_select", &obj.voice_select),
        ] {
            if let Some(id) = voice
                && !db.audio_events.sound_effects.contains_key(id.as_str())
            {
                errors.push(format!("object {obj_name:?}: missing {label} {id:?}"));
            }
        }
    }
    for (power_name, power) in &db.powers.powers {
        if let Some(sound) = &power.initiate_sound
            && !db.audio_events.sound_effects.contains_key(sound.as_str())
        {
            errors.push(format!(
                "power {power_name:?}: missing initiate_sound {sound:?}"
            ));
        }
    }
    for (faction_name, faction) in &db.factions.factions {
        for (label, music) in [
            ("ambient_music", &faction.ambient_music),
            ("combat_music", &faction.combat_music),
            ("score_music", &faction.score_music),
        ] {
            if !db.audio_events.music.contains_key(music) {
                errors.push(format!(
                    "faction {faction_name:?}: missing {label} {music:?}"
                ));
            }
        }
    }
}

fn check_audio_settings(db: &GameDatabase, errors: &mut Vec<String>) {
    let s = &db.audio_events.settings;
    let positive = [
        ("audio_footprint_bytes", s.audio_footprint_bytes),
        ("output_rate", s.output_rate),
        ("output_bits", s.output_bits),
        ("output_channels", s.output_channels),
        ("sample_count_2d", s.sample_count_2d),
        ("sample_count_3d", s.sample_count_3d),
        ("stream_count", s.stream_count),
    ];
    for (label, value) in positive {
        if value <= 0 {
            errors.push(format!(
                "audio settings: {label} must be positive, got {value}"
            ));
        }
    }
    let nonneg = [
        ("min_sample_volume", s.min_sample_volume),
        ("default_sound_volume", s.default_sound_volume),
        ("default_3d_sound_volume", s.default_3d_sound_volume),
        ("default_speech_volume", s.default_speech_volume),
        ("default_music_volume", s.default_music_volume),
        (
            "default_money_transaction_volume",
            s.default_money_transaction_volume,
        ),
        ("relative_2d_volume", s.relative_2d_volume),
        ("global_min_range", s.global_min_range),
        ("global_max_range", s.global_max_range),
        (
            "time_between_drawable_sounds_ms",
            s.time_between_drawable_sounds_ms,
        ),
        ("time_to_fade_audio_ms", s.time_to_fade_audio_ms),
        (
            "microphone_max_percent_between_ground_and_camera",
            s.microphone_max_percent_between_ground_and_camera,
        ),
        ("zoom_sound_volume_percent", s.zoom_sound_volume_percent),
    ];
    for (label, value) in nonneg {
        if value < 0 {
            errors.push(format!(
                "audio settings: {label} must be non-negative, got {value}"
            ));
        }
    }
    for (label, value) in [
        (
            "microphone_height_above_terrain",
            s.microphone_height_above_terrain,
        ),
        ("zoom_min_distance", s.zoom_min_distance),
        ("zoom_max_distance", s.zoom_max_distance),
    ] {
        if !value.is_finite() || value < 0.0 {
            errors.push(format!("audio settings: {label} invalid {value}"));
        }
    }
    if s.global_min_range > s.global_max_range {
        errors.push("audio settings: global_min_range exceeds global_max_range".to_string());
    }
    if s.zoom_min_distance > s.zoom_max_distance {
        errors.push("audio settings: zoom_min_distance exceeds zoom_max_distance".to_string());
    }
    if s.sounds_extension.is_empty() || !s.sounds_extension.is_ascii() {
        errors.push("audio settings: invalid sounds_extension".to_string());
    }
}

// ---------------------------------------------------------------------------
// Armor, locomotors, objects, weapons, fx/ocl
// ---------------------------------------------------------------------------

fn check_armor(db: &GameDatabase, errors: &mut Vec<String>) {
    let mut damage_types = BTreeSet::new();
    for dt in &db.armors.damage_types {
        if dt.is_empty() || !dt.is_ascii() || !damage_types.insert(dt.clone()) {
            errors.push(format!("armor.data.damage_types: invalid/duplicate {dt:?}"));
        }
    }
    if !damage_types.contains("DEFAULT") {
        errors.push("armor.data.damage_types: missing DEFAULT".to_string());
    }
    for (name, armor) in &db.armors.armors {
        let ctx = format!("armor[{name:?}]");
        if armor.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", armor.name));
        }
        for (label, map) in [
            ("raw_multipliers", &armor.raw_multipliers),
            ("resolved_multipliers", &armor.resolved_multipliers),
        ] {
            let full = label == "resolved_multipliers";
            if full && map.len() != damage_types.len() {
                errors.push(format!(
                    "{ctx}.{label}: expected {} keys, got {}",
                    damage_types.len(),
                    map.len()
                ));
            }
            if !full && !map.contains_key("DEFAULT") {
                errors.push(format!("{ctx}.{label}: missing DEFAULT"));
            }
            for dt in &damage_types {
                match map.get(dt) {
                    Some(raw) => {
                        let _ = canonical_nonneg(raw, &format!("{ctx}.{label}.{dt}"), errors);
                    }
                    None if full => {
                        errors.push(format!("{ctx}.{label}: missing damage type {dt:?}"))
                    }
                    None => {}
                }
            }
            for key in map.keys() {
                if !damage_types.contains(key) {
                    errors.push(format!("{ctx}.{label}: unknown damage type {key:?}"));
                }
            }
        }
    }
}

fn check_locomotors(db: &GameDatabase, errors: &mut Vec<String>) {
    for (name, loco) in &db.locomotors.locomotors {
        let ctx = format!("locomotor[{name:?}]");
        if loco.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", loco.name));
        }
        for (label, raw) in [
            ("acceleration", Some(loco.acceleration.as_str())),
            ("braking", Some(loco.braking.as_str())),
            ("min_turn_speed", Some(loco.min_turn_speed.as_str())),
            ("speed", Some(loco.speed.as_str())),
            ("speed_damaged", Some(loco.speed_damaged.as_str())),
            ("turn_rate", Some(loco.turn_rate.as_str())),
            ("turn_rate_damaged", Some(loco.turn_rate_damaged.as_str())),
            ("lift", loco.lift.as_deref()),
            ("lift_damaged", loco.lift_damaged.as_deref()),
            ("min_speed", loco.min_speed.as_deref()),
            ("preferred_height", loco.preferred_height.as_deref()),
        ] {
            if let Some(raw) = raw {
                let _ = canonical_nonneg(raw, &format!("{ctx}.{label}"), errors);
            }
        }
        if loco.surfaces.is_empty() || loco.surfaces.iter().any(|s| s.is_empty()) {
            errors.push(format!("{ctx}: invalid surfaces"));
        }
        if loco.appearance.is_empty() || loco.z_axis_behavior.is_empty() {
            errors.push(format!("{ctx}: empty appearance/z_axis_behavior"));
        }
    }
}

fn check_objects(db: &GameDatabase, errors: &mut Vec<String>) {
    if !db.objects.objects.contains_key("DefaultThingTemplate") {
        errors.push("objects.data: missing DefaultThingTemplate".to_string());
    }
    for (name, obj) in &db.objects.objects {
        check_object(db, name, obj, errors);
    }
}

fn check_object(db: &GameDatabase, name: &str, obj: &ObjectTemplateDef, errors: &mut Vec<String>) {
    let ctx = format!("object[{name:?}]");
    if obj.name != name {
        errors.push(format!("{ctx}: name mismatch {:?}", obj.name));
    }
    if name != "DefaultThingTemplate" {
        check_key_exists(
            db,
            obj.display_key.as_str(),
            &format!("{ctx}.display_key"),
            errors,
        );
    }
    if !matches!(
        obj.category.as_str(),
        "abstract_default" | "building" | "unit" | "world"
    ) {
        errors.push(format!("{ctx}: invalid category {:?}", obj.category));
    }
    if !matches!(obj.side.as_str(), "America" | "China" | "GLA" | "Civilian") {
        errors.push(format!("{ctx}: invalid side {:?}", obj.side));
    }
    if !matches!(obj.geometry.shape.as_str(), "BOX" | "CYLINDER" | "SPHERE") {
        errors.push(format!(
            "{ctx}: invalid geometry shape {:?}",
            obj.geometry.shape
        ));
    }
    let _ = canonical_nonneg(
        &obj.build_time_sec,
        &format!("{ctx}.build_time_sec"),
        errors,
    );
    let _ = canonical_positive(&obj.scale, &format!("{ctx}.scale"), errors);
    if name == "DefaultThingTemplate" && obj.scale != "1" {
        errors.push(format!("{ctx}: DefaultThingTemplate scale must be '1'"));
    }
    let _ = canonical_nonneg(&obj.vision_range, &format!("{ctx}.vision_range"), errors);
    let _ = canonical_nonneg(
        &obj.shroud_clearing_range,
        &format!("{ctx}.shroud_clearing_range"),
        errors,
    );
    let _ = canonical_nonneg(
        &obj.geometry.height,
        &format!("{ctx}.geometry.height"),
        errors,
    );
    let _ = canonical_nonneg(
        &obj.geometry.major_radius,
        &format!("{ctx}.geometry.major_radius"),
        errors,
    );
    let _ = canonical_nonneg(
        &obj.geometry.minor_radius,
        &format!("{ctx}.geometry.minor_radius"),
        errors,
    );
    let _ = canonical_nonneg(
        &obj.initial_health,
        &format!("{ctx}.initial_health"),
        errors,
    );
    let _ = canonical_nonneg(&obj.max_health, &format!("{ctx}.max_health"), errors);
    if let Some(mass) = &obj.physics_mass {
        let _ = canonical_nonneg(mass, &format!("{ctx}.physics_mass"), errors);
    }
    if obj.build_cost < 0
        || obj.crush_level < 0
        || obj.garrison_max < 0
        || obj.harvest_boxes < 0
        || obj.max_boxes < 0
        || obj.supply_capacity < 0
        || obj.transport_slots < 0
    {
        errors.push(format!("{ctx}: negative numeric field"));
    }
    if let Some(ticks) = obj.lifetime_ticks
        && ticks < 0
    {
        errors.push(format!("{ctx}: lifetime_ticks must be non-negative"));
    }
    if let Some(boxes) = obj.supply_source_boxes
        && boxes <= 0
    {
        errors.push(format!("{ctx}: supply_source_boxes must be positive"));
    }
    if let Some(armor) = &obj.armor
        && !db.armors.armors.contains_key(armor.as_str())
    {
        errors.push(format!("{ctx}: unknown armor {armor:?}"));
    }
    if let Some(loco) = &obj.locomotor
        && !db.locomotors.locomotors.contains_key(loco.as_str())
    {
        errors.push(format!("{ctx}: unknown locomotor {loco:?}"));
    }
    for weapon in obj.weapon_slots.values() {
        if !db.weapons.weapons.contains_key(weapon.as_str()) {
            errors.push(format!("{ctx}: unknown weapon {weapon:?}"));
        }
    }
    if obj
        .weapon_slots
        .keys()
        .any(|slot| !matches!(slot.as_str(), "PRIMARY" | "SECONDARY" | "TERTIARY"))
    {
        errors.push(format!("{ctx}: invalid weapon slot name"));
    }
    for prereq in &obj.prereqs {
        if !db.objects.objects.contains_key(prereq.as_str()) {
            errors.push(format!("{ctx}: unknown prereq {prereq:?}"));
        }
        if prereq.as_str() == name {
            errors.push(format!("{ctx}: self prereq"));
        }
    }
    if let Some(cs) = &obj.command_set
        && !db.commands.command_sets.contains_key(cs.as_str())
    {
        errors.push(format!("{ctx}: unknown command_set {cs:?}"));
    }
    if let Some(power) = &obj.special_power
        && !db.powers.powers.contains_key(power.as_str())
    {
        errors.push(format!("{ctx}: unknown special_power {power:?}"));
    }
    if let Some(fx) = &obj.death_fx
        && !db.fx.fx_lists.contains_key(fx.as_str())
    {
        errors.push(format!("{ctx}: unknown death_fx {fx:?}"));
    }
    if let Some(ocl) = &obj.death_ocl
        && !db.ocl.ocls.contains_key(ocl.as_str())
    {
        errors.push(format!("{ctx}: unknown death_ocl {ocl:?}"));
    }
    if obj.auto_deposit.is_some() && !obj.modules.iter().any(|m| m == "AutoDepositUpdate") {
        errors.push(format!("{ctx}: auto_deposit requires AutoDepositUpdate"));
    }
    if let Some(auto) = &obj.auto_deposit
        && (auto.amount <= 0 || auto.period_ticks <= 0)
    {
        errors.push(format!(
            "{ctx}: auto_deposit requires positive amount/period"
        ));
    }
    if let Some(heal) = &obj.heal_aura {
        if heal.amount <= 0 || heal.period_ticks <= 0 {
            errors.push(format!("{ctx}: heal_aura requires positive amount/period"));
        }
        let _ = canonical_nonneg(&heal.radius, &format!("{ctx}.heal_aura.radius"), errors);
    }
    if let Some(prod) = &obj.production {
        if !(1..=9).contains(&prod.max_queue) {
            errors.push(format!("{ctx}: production.max_queue out of range"));
        }
        for (label, arr) in [
            ("exit_offset", &prod.exit_offset),
            ("rally_offset", &prod.rally_offset),
        ] {
            for (idx, v) in arr.iter().enumerate() {
                let _ = canonical_decimal(v, &format!("{ctx}.production.{label}[{idx}]"), errors);
            }
        }
    }
    if let Some(demo) = &obj.demo_trap {
        if demo.arming_ticks <= 0 || demo.description.is_empty() {
            errors.push(format!("{ctx}: invalid demo_trap"));
        }
        let _ = canonical_positive(
            &demo.trigger_radius,
            &format!("{ctx}.demo_trap.trigger_radius"),
            errors,
        );
    }
    if let Some(glb) = &obj.model_glb {
        if model_glb_stem(glb).is_none() {
            errors.push(format!("{ctx}: non-canonical model_glb {glb:?}"));
        }
        if !is_canonical_stem(&obj.model) || *glb != format!("models/{}.glb", obj.model) {
            errors.push(format!(
                "{ctx}: model_glb {glb:?} does not match model {:?}",
                obj.model
            ));
        }
    } else if name != "DefaultThingTemplate" {
        errors.push(format!("{ctx}: missing model_glb"));
    }
    if obj.model.is_empty() {
        errors.push(format!("{ctx}: empty model"));
    }
    if obj.modules.is_empty() {
        errors.push(format!("{ctx}: empty modules"));
    }
    if obj.modules.iter().any(|m| m.is_empty()) {
        errors.push(format!("{ctx}: empty module name"));
    }
    check_weapon_mount(obj, &ctx, errors);
}

fn model_glb_stem(raw: &str) -> Option<&str> {
    let rest = raw.strip_prefix("models/")?;
    strip_canonical_suffix(rest, ".glb")
}

fn check_weapon_mount(obj: &ObjectTemplateDef, ctx: &str, errors: &mut Vec<String>) {
    let mount = &obj.weapon_mount;
    if mount.barrel_count < 0 {
        errors.push(format!("{ctx}: negative barrel_count"));
    }
    if mount.has_turret {
        if mount
            .turret_pivot
            .as_deref()
            .is_none_or(|p| p.trim().is_empty())
        {
            errors.push(format!("{ctx}: turret missing turret_pivot"));
        }
        if mount
            .pitch_pivot
            .as_deref()
            .is_none_or(|p| p.trim().is_empty())
        {
            errors.push(format!("{ctx}: turret missing pitch_pivot"));
        }
    }
    for (label, rate) in [
        ("pitch_rate_deg_per_sec", &mount.pitch_rate_deg_per_sec),
        (
            "turret_turn_rate_deg_per_sec",
            &mount.turret_turn_rate_deg_per_sec,
        ),
    ] {
        if let Some(raw) = rate {
            let _ = canonical_nonneg(raw, &format!("{ctx}.weapon_mount.{label}"), errors);
        }
    }
    for (idx, pivot) in mount.muzzle_pivots.iter().enumerate() {
        if pivot.name.is_empty() {
            errors.push(format!("{ctx}: muzzle_pivots[{idx}] empty name"));
        }
        for (label, arr) in [
            ("offset_godot", &pivot.offset_godot),
            ("offset_sage", &pivot.offset_sage),
        ] {
            for (comp, v) in arr.iter().enumerate() {
                let _ = canonical_decimal(
                    v,
                    &format!("{ctx}.weapon_mount.muzzle_pivots[{idx}].{label}[{comp}]"),
                    errors,
                );
            }
        }
    }
}

fn check_weapons(db: &GameDatabase, errors: &mut Vec<String>) {
    let damage_types: BTreeSet<&str> = db.armors.damage_types.iter().map(String::as_str).collect();
    for (name, weapon) in &db.weapons.weapons {
        let ctx = format!("weapon[{name:?}]");
        if weapon.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", weapon.name));
        }
        if !damage_types.contains(weapon.damage_type.as_str()) {
            errors.push(format!(
                "{ctx}: unknown damage_type {:?}",
                weapon.damage_type
            ));
        }
        if let Some(proj) = &weapon.projectile_object
            && !db.objects.objects.contains_key(proj.as_str())
        {
            errors.push(format!("{ctx}: unknown projectile_object {proj:?}"));
        }
        if weapon.fire_fx.is_empty() || !db.fx.fx_lists.contains_key(&weapon.fire_fx) {
            errors.push(format!(
                "{ctx}: empty or unknown fire_fx {:?}",
                weapon.fire_fx
            ));
        }
        if weapon.detonation_fx.is_empty() || !db.fx.fx_lists.contains_key(&weapon.detonation_fx) {
            errors.push(format!(
                "{ctx}: empty or unknown detonation_fx {:?}",
                weapon.detonation_fx
            ));
        }
        let attack = canonical_nonneg(&weapon.attack_range, &format!("{ctx}.attack_range"), errors);
        let min_r = canonical_nonneg(&weapon.min_range, &format!("{ctx}.min_range"), errors);
        if let (Some(max_r), Some(min_r)) = (attack, min_r)
            && min_r > max_r
        {
            errors.push(format!("{ctx}: min_range exceeds attack_range"));
        }
        let _ = canonical_nonneg(&weapon.damage, &format!("{ctx}.damage"), errors);
        let _ = canonical_nonneg(
            &weapon.damage_radius,
            &format!("{ctx}.damage_radius"),
            errors,
        );
        let _ = canonical_nonneg(&weapon.weapon_speed, &format!("{ctx}.weapon_speed"), errors);
        if weapon.clip_size < 0
            || weapon.delay_ms < 0
            || weapon.delay_ticks < 0
            || weapon.clip_reload_ms < 0
            || weapon.clip_reload_ticks < 0
        {
            errors.push(format!("{ctx}: negative timing/ammo value"));
        }
        if ceil_ticks_ms(weapon.delay_ms) != Some(weapon.delay_ticks) {
            errors.push(format!(
                "{ctx}: delay_ticks {} != ceil({}ms)",
                weapon.delay_ticks, weapon.delay_ms
            ));
        }
        if ceil_ticks_ms(weapon.clip_reload_ms) != Some(weapon.clip_reload_ticks) {
            errors.push(format!(
                "{ctx}: clip_reload_ticks {} != ceil({}ms)",
                weapon.clip_reload_ticks, weapon.clip_reload_ms
            ));
        }
        let mut seen_affects = BTreeSet::new();
        for affect in &weapon.radius_damage_affects {
            if !matches!(affect.as_str(), "ALLIES" | "ENEMIES" | "NEUTRALS")
                || !seen_affects.insert(affect.as_str())
            {
                errors.push(format!("{ctx}: invalid radius_damage_affects {affect:?}"));
            }
        }
        if weapon.death_type.is_empty() {
            errors.push(format!("{ctx}: empty death_type"));
        }
    }
}

fn check_fx_and_ocl(db: &GameDatabase, errors: &mut Vec<String>) {
    let damage_types: BTreeSet<&str> = db.armors.damage_types.iter().map(String::as_str).collect();
    for (name, fx) in &db.fx.fx_lists {
        let ctx = format!("fx_list[{name:?}]");
        if fx.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", fx.name));
        }
        for particle in &fx.particle_systems {
            if !db.fx.particle_systems.contains_key(particle) {
                errors.push(format!("{ctx}: unknown ParticleSystem {particle:?}"));
            }
        }
        for shake in &fx.view_shakes {
            if !matches!(shake.as_str(), "NORMAL" | "STRONG" | "SUBTLE") {
                errors.push(format!("{ctx}: invalid view_shake {shake:?}"));
            }
        }
    }
    let dfx = &db.fx.damage_fx;
    if dfx.name.is_empty() {
        errors.push("damage_fx: empty name".to_string());
    }
    for (label, map) in [("major_fx", &dfx.major_fx), ("minor_fx", &dfx.minor_fx)] {
        if !map.contains_key("DEFAULT") {
            errors.push(format!("damage_fx.{label}: missing DEFAULT"));
        }
        for (dt, fx_ref) in map {
            if !damage_types.contains(dt.as_str()) {
                errors.push(format!("damage_fx.{label}: unknown damage type {dt:?}"));
            }
            if !db.fx.fx_lists.contains_key(fx_ref.as_str()) {
                errors.push(format!("damage_fx.{label}.{dt}: unknown FXList {fx_ref:?}"));
            }
        }
    }
    for (label, map) in [
        ("amount_for_major_fx", &dfx.amount_for_major_fx),
        ("throttle_time_ms", &dfx.throttle_time_ms),
    ] {
        if !map.contains_key("DEFAULT") {
            errors.push(format!("damage_fx.{label}: missing DEFAULT"));
        }
        for (dt, value) in map {
            if !damage_types.contains(dt.as_str()) {
                errors.push(format!("damage_fx.{label}: unknown damage type {dt:?}"));
            }
            if *value < 0 {
                errors.push(format!("damage_fx.{label}.{dt}: negative value"));
            }
        }
    }
    for (name, ps) in &db.fx.particle_systems {
        let ctx = format!("particle_system[{name:?}]");
        if ps.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", ps.name));
        }
        if strip_canonical_suffix(&ps.texture, ".png").is_none() {
            errors.push(format!("{ctx}: non-canonical texture {:?}", ps.texture));
        }
        if ps.fields.is_empty() || ps.fields.keys().any(|k| k.is_empty()) {
            errors.push(format!("{ctx}: invalid fields map"));
        }
    }
    for (name, ocl) in &db.ocl.ocls {
        let ctx = format!("ocl[{name:?}]");
        if ocl.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", ocl.name));
        }
        if ocl.entries.is_empty() {
            errors.push(format!("{ctx}: no entries"));
        }
        for (idx, entry) in ocl.entries.iter().enumerate() {
            let ectx = format!("{ctx}.entries[{idx}]");
            if entry.count <= 0 {
                errors.push(format!("{ectx}: count must be positive"));
            }
            match entry.kind.as_str() {
                "CreateObject" => {
                    if entry.object_names.is_empty() {
                        errors.push(format!("{ectx}: CreateObject has no object_names"));
                    }
                }
                "CreateDebris" => {
                    if entry.model_names.is_empty() {
                        errors.push(format!("{ectx}: CreateDebris has no model_names"));
                    }
                }
                other => errors.push(format!("{ectx}: unknown kind {other:?}")),
            }
            for obj_name in &entry.object_names {
                if !db.objects.objects.contains_key(obj_name.as_str()) {
                    errors.push(format!("{ectx}: unknown object {obj_name:?}"));
                }
            }
            for model in &entry.model_names {
                if model.is_empty() {
                    errors.push(format!("{ectx}: empty model name"));
                }
            }
            for (label, raw) in [
                ("mass", entry.mass.as_deref()),
                ("min_dist_a", entry.min_dist_a.as_deref()),
                ("min_dist_b", entry.min_dist_b.as_deref()),
            ] {
                if let Some(raw) = raw {
                    let _ = canonical_nonneg(raw, &format!("{ectx}.{label}"), errors);
                }
            }
            for disp in &entry.disposition {
                if disp.is_empty() {
                    errors.push(format!("{ectx}: empty disposition"));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Commands, upgrades, sciences, powers
// ---------------------------------------------------------------------------

fn check_commands(db: &GameDatabase, errors: &mut Vec<String>, mapped_names: &BTreeSet<String>) {
    for (name, button) in &db.commands.command_buttons {
        let ctx = format!("command_button[{name:?}]");
        if button.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", button.name));
        }
        if button.command.ui_kind() != button.ui_kind {
            errors.push(format!(
                "{ctx}: ui_kind {:?} != command mapping {:?}",
                button.ui_kind,
                button.command.ui_kind()
            ));
        }
        if !matches!(
            button.border_type.as_str(),
            "ACTION" | "BUILD" | "SYSTEM" | "UPGRADE"
        ) {
            errors.push(format!(
                "{ctx}: invalid border_type {:?}",
                button.border_type
            ));
        }
        let mut seen_options = BTreeSet::new();
        for option in &button.options {
            if !matches!(
                option.as_str(),
                "NEED_SPECIAL_POWER_SCIENCE"
                    | "NEED_TARGET_POS"
                    | "OK_FOR_MULTI_SELECT"
                    | "TARGET_OBJECT"
            ) || !seen_options.insert(option.as_str())
            {
                errors.push(format!("{ctx}: invalid/duplicate option {option:?}"));
            }
        }
        if button.cost.is_some_and(|cost| cost < 0) {
            errors.push(format!("{ctx}: negative cost"));
        }
        if let Some(obj) = &button.target_object
            && !db.objects.objects.contains_key(obj.as_str())
        {
            errors.push(format!("{ctx}: unknown target_object {obj:?}"));
        }
        if let Some(upgrade) = &button.target_upgrade
            && !db.upgrades.upgrades.contains_key(upgrade.as_str())
        {
            errors.push(format!("{ctx}: unknown target_upgrade {upgrade:?}"));
        }
        if let Some(science) = &button.target_science
            && !db.sciences.sciences.contains_key(science.as_str())
        {
            errors.push(format!("{ctx}: unknown target_science {science:?}"));
        }
        if let Some(power) = &button.target_special_power
            && !db.powers.powers.contains_key(power.as_str())
        {
            errors.push(format!("{ctx}: unknown target_special_power {power:?}"));
        }
        if !mapped_names.contains(button.image.as_str()) {
            errors.push(format!("{ctx}: unknown image {:?}", button.image));
        }
        check_key_exists(
            db,
            button.text_label_key.as_str(),
            &format!("{ctx}.text_label_key"),
            errors,
        );
        if let Some(desc_key) = &button.desc_label_key {
            check_key_exists(
                db,
                desc_key.as_str(),
                &format!("{ctx}.desc_label_key"),
                errors,
            );
        }
    }
    for (name, slots) in &db.commands.command_sets {
        let ctx = format!("command_set[{name:?}]");
        if i64::try_from(slots.len()).unwrap_or(i64::MAX) > db.commands.max_slots {
            errors.push(format!("{ctx}: exceeds max_slots"));
        }
        let mut seen = BTreeSet::new();
        for button in slots {
            if !seen.insert(button.as_str()) {
                errors.push(format!("{ctx}: duplicate button {button:?}"));
            }
            if !db.commands.command_buttons.contains_key(button.as_str()) {
                errors.push(format!("{ctx}: unknown button {button:?}"));
            }
        }
    }
    for (obj_name, set_name) in &db.commands.object_command_set_overrides {
        if !db.objects.objects.contains_key(obj_name) {
            errors.push(format!("command_set override: unknown object {obj_name:?}"));
        }
        if !db.commands.command_sets.contains_key(set_name.as_str()) {
            errors.push(format!(
                "command_set override for {obj_name:?}: unknown set {set_name:?}"
            ));
        }
    }
}

fn check_upgrades(db: &GameDatabase, errors: &mut Vec<String>, mapped_names: &BTreeSet<String>) {
    let damage_types: BTreeSet<&str> = db.armors.damage_types.iter().map(String::as_str).collect();
    for (name, upgrade) in &db.upgrades.upgrades {
        let ctx = format!("upgrade[{name:?}]");
        if upgrade.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", upgrade.name));
        }
        if upgrade.upgrade_type != "PLAYER" {
            errors.push(format!("{ctx}: unexpected type {:?}", upgrade.upgrade_type));
        }
        if upgrade.build_cost < 0 || upgrade.build_ticks < 0 || upgrade.truthful_desc.is_empty() {
            errors.push(format!("{ctx}: invalid cost/ticks/description"));
        }
        if let Some(sec) = canonical_nonneg(
            &upgrade.build_time_sec,
            &format!("{ctx}.build_time_sec"),
            errors,
        ) && ceil_ticks_seconds_decimal(sec) != Some(upgrade.build_ticks)
        {
            errors.push(format!(
                "{ctx}: build_ticks {} != ceil({}s)",
                upgrade.build_ticks, upgrade.build_time_sec
            ));
        }
        if let Some(prereq) = &upgrade.prereq {
            if !db.upgrades.upgrades.contains_key(prereq.as_str()) {
                errors.push(format!("{ctx}: unknown prereq {prereq:?}"));
            }
            if prereq.as_str() == name {
                errors.push(format!("{ctx}: self prereq"));
            }
        }
        if !mapped_names.contains(upgrade.button_image.as_str()) {
            errors.push(format!(
                "{ctx}: unknown button_image {:?}",
                upgrade.button_image
            ));
        }
        check_key_exists(
            db,
            upgrade.display_key.as_str(),
            &format!("{ctx}.display_key"),
            errors,
        );
        check_key_exists(
            db,
            upgrade.desc_key.as_str(),
            &format!("{ctx}.desc_key"),
            errors,
        );
        let sites = &upgrade.purchase_sites;
        if sites.buildings.is_empty() || sites.command_sets.is_empty() {
            errors.push(format!("{ctx}: purchase_sites must not be empty"));
        }
        for building in &sites.buildings {
            if !db.objects.objects.contains_key(building.as_str()) {
                errors.push(format!("{ctx}: unknown purchase building {building:?}"));
            }
        }
        match db.commands.command_buttons.get(sites.button.as_str()) {
            Some(button) => {
                if button.target_upgrade.as_ref()
                    != Some(&crate::ids::UpgradeId::from(name.as_str()))
                {
                    errors.push(format!(
                        "{ctx}: purchase button target_upgrade mismatch {:?}",
                        button.target_upgrade
                    ));
                }
            }
            None => errors.push(format!("{ctx}: unknown purchase button {:?}", sites.button)),
        }
        let mut in_any_set = false;
        for set_name in &sites.command_sets {
            match db.commands.command_sets.get(set_name.as_str()) {
                Some(slots) => {
                    if slots.iter().any(|b| b == &sites.button) {
                        in_any_set = true;
                    } else {
                        errors.push(format!(
                            "{ctx}: purchase button missing from command set {set_name:?}"
                        ));
                    }
                }
                None => errors.push(format!("{ctx}: unknown purchase command_set {set_name:?}")),
            }
        }
        if !in_any_set {
            errors.push(format!(
                "{ctx}: purchase button is not bound in any command set"
            ));
        }
        check_upgrade_effect(upgrade, &ctx, &damage_types, errors);
    }
}

fn check_upgrade_effect(
    upgrade: &crate::tables::UpgradeDef,
    ctx: &str,
    damage_types: &BTreeSet<&str>,
    errors: &mut Vec<String>,
) {
    match &upgrade.effect {
        UpgradeEffect::DamageTypeResist(params) => {
            check_damage_type_resist(params, ctx, damage_types, errors);
        }
        UpgradeEffect::AutoDepositBonus(params) => {
            if params.bonus_bps <= 0 {
                errors.push(format!("{ctx}: bonus_bps must be positive"));
            }
        }
        UpgradeEffect::EmpMinesDeploy(params) => {
            check_emp_mines(params, ctx, errors);
        }
        UpgradeEffect::DamageTakenMult(params) => {
            let _ = canonical_positive(&params.mult, &format!("{ctx}.effect.mult"), errors);
            if params.target_kinds.is_empty() {
                errors.push(format!("{ctx}: empty target_kinds"));
            }
        }
        UpgradeEffect::Radar(params) => {
            if params.side.is_empty() {
                errors.push(format!("{ctx}: empty radar side"));
            }
        }
        UpgradeEffect::CohesionAura(params) => {
            check_cohesion(params, ctx, errors);
        }
        UpgradeEffect::WorkerSpeedAndCapacity(params) => {
            check_worker_upgrade(params, ctx, errors);
        }
        UpgradeEffect::UnlockCapture(_) => {}
        UpgradeEffect::DamageTypeBonus(params) => {
            check_damage_type_bonus(params, ctx, damage_types, errors);
        }
        UpgradeEffect::OutOfCombatRegen(params) => {
            check_out_of_combat(params, ctx, errors);
        }
    }
}

fn check_damage_type_resist(
    params: &DamageTypeResistParams,
    ctx: &str,
    damage_types: &BTreeSet<&str>,
    errors: &mut Vec<String>,
) {
    for (dt, raw) in &params.armor_override {
        if !damage_types.contains(dt.as_str()) {
            errors.push(format!("{ctx}: unknown armor_override damage type {dt:?}"));
        }
        let _ = canonical_nonneg(raw, &format!("{ctx}.effect.armor_override.{dt}"), errors);
    }
    for (dt, raw) in &params.damage_mult {
        if !damage_types.contains(dt.as_str()) {
            errors.push(format!("{ctx}: unknown damage_mult damage type {dt:?}"));
        }
        let _ = canonical_positive(raw, &format!("{ctx}.effect.damage_mult.{dt}"), errors);
    }
    if params.target_kinds.is_empty() {
        errors.push(format!("{ctx}: empty target_kinds"));
    }
}

fn check_emp_mines(params: &EmpMinesDeployParams, ctx: &str, errors: &mut Vec<String>) {
    if params.ability_cooldown_ticks <= 0
        || params.ability_cost < 0
        || params.arm_ticks <= 0
        || params.emp_ticks <= 0
        || params.explosion_damage < 0
        || params.mines_per_ability <= 0
        || params.ring_max_mines_per_structure <= 0
    {
        errors.push(format!("{ctx}: invalid emp_mines_deploy numeric field"));
    }
    for (label, raw) in [
        ("ability_spread_radius", &params.ability_spread_radius),
        ("blast_radius", &params.blast_radius),
        ("ring_perimeter_spacing", &params.ring_perimeter_spacing),
        ("ring_radius_padding", &params.ring_radius_padding),
        ("trigger_radius", &params.trigger_radius),
    ] {
        let _ = canonical_nonneg(raw, &format!("{ctx}.effect.{label}"), errors);
    }
}

fn check_cohesion(params: &CohesionAuraParams, ctx: &str, errors: &mut Vec<String>) {
    if params.applies_to_sides.is_empty()
        || params.check_interval_ticks <= 0
        || params.min_group_size < 2
        || params.exclude_kinds.is_empty()
    {
        errors.push(format!("{ctx}: invalid cohesion_aura params"));
    }
    let _ = canonical_nonneg(
        &params.cohesion_radius,
        &format!("{ctx}.effect.cohesion_radius"),
        errors,
    );
    let _ = canonical_positive(
        &params.damage_mult,
        &format!("{ctx}.effect.damage_mult"),
        errors,
    );
    let _ = canonical_positive(
        &params.speed_mult,
        &format!("{ctx}.effect.speed_mult"),
        errors,
    );
}

fn check_worker_upgrade(
    params: &WorkerSpeedAndCapacityParams,
    ctx: &str,
    errors: &mut Vec<String>,
) {
    if params.extra_boxes < 0 || params.target_unit.as_str().is_empty() {
        errors.push(format!("{ctx}: invalid worker_speed_and_capacity params"));
    }
    let _ = canonical_positive(
        &params.speed_mult,
        &format!("{ctx}.effect.speed_mult"),
        errors,
    );
}

fn check_damage_type_bonus(
    params: &DamageTypeBonusParams,
    ctx: &str,
    damage_types: &BTreeSet<&str>,
    errors: &mut Vec<String>,
) {
    if params.damage_types.is_empty() {
        errors.push(format!("{ctx}: empty damage_types"));
    }
    for dt in &params.damage_types {
        if !damage_types.contains(dt.as_str()) {
            errors.push(format!("{ctx}: unknown damage type {dt:?}"));
        }
    }
    let _ = canonical_positive(
        &params.damage_mult,
        &format!("{ctx}.effect.damage_mult"),
        errors,
    );
}

fn check_out_of_combat(params: &OutOfCombatRegenParams, ctx: &str, errors: &mut Vec<String>) {
    if params.out_of_combat_delay_ticks <= 0
        || params.regen_bps_per_second <= 0
        || params.target_kinds.is_empty()
    {
        errors.push(format!("{ctx}: invalid out_of_combat_regen params"));
    }
}

fn check_sciences(db: &GameDatabase, errors: &mut Vec<String>, mapped_names: &BTreeSet<String>) {
    let mut grantable_total = 0_usize;
    let mut grantable_by_side: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, science) in &db.sciences.sciences {
        let ctx = format!("science[{name:?}]");
        if science.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", science.name));
        }
        if !db.factions.factions.contains_key(&science.faction_side) {
            errors.push(format!(
                "{ctx}: invalid faction_side {:?}",
                science.faction_side
            ));
        }
        if !mapped_names.contains(science.cameo.as_str()) {
            errors.push(format!("{ctx}: unknown cameo {:?}", science.cameo));
        }
        check_key_exists(
            db,
            science.display_key.as_str(),
            &format!("{ctx}.display_key"),
            errors,
        );
        check_key_exists(
            db,
            science.desc_key.as_str(),
            &format!("{ctx}.desc_key"),
            errors,
        );
        if science.point_cost < 0 {
            errors.push(format!("{ctx}: negative point_cost"));
        }
        for prereq in &science.prereq_sciences {
            if !db.sciences.sciences.contains_key(prereq.as_str()) {
                errors.push(format!("{ctx}: unknown prereq_science {prereq:?}"));
            }
        }
        if science.is_grantable {
            grantable_total += 1;
            grantable_by_side
                .entry(science.faction_side.as_str())
                .or_default()
                .push(name.as_str());
            let has_power = science.mapped_power.is_some();
            let has_passive = science.passive_effect.is_some();
            if has_power == has_passive {
                errors.push(format!(
                    "{ctx}: grantable science must bind exactly one power or passive effect"
                ));
            }
            if let Some(power_name) = &science.mapped_power {
                match db.powers.powers.get(power_name.as_str()) {
                    Some(power) => {
                        if power.required_science.as_ref().map(|s| s.as_str())
                            != Some(name.as_str())
                        {
                            errors.push(format!(
                                "{ctx}: mapped_power {power_name:?} required_science mismatch"
                            ));
                        }
                    }
                    None => errors.push(format!("{ctx}: unknown mapped_power {power_name:?}")),
                }
            }
            if let Some(passive) = &science.passive_effect {
                if name != "SCIENCE_INS_BOUNTY" {
                    errors.push(format!(
                        "{ctx}: unexpected passive effect on non-bounty science"
                    ));
                }
                if passive.kind != "kill_cost_bounty" {
                    errors.push(format!(
                        "{ctx}: unknown passive effect kind {:?}",
                        passive.kind
                    ));
                }
                if passive.point_cost != 1 || science.point_cost != 1 {
                    errors.push(format!("{ctx}: bounty passive point_cost must be 1"));
                }
                if passive.truthful_desc.is_empty() {
                    errors.push(format!("{ctx}: empty passive truthful_desc"));
                }
                if passive.params.bounty_fraction != "0.2" {
                    errors.push(format!(
                        "{ctx}: bounty_fraction must be \"0.2\", got {:?}",
                        passive.params.bounty_fraction
                    ));
                }
                if passive.params.rounding != "ceil" {
                    errors.push(format!(
                        "{ctx}: unsupported passive rounding {:?}",
                        passive.params.rounding
                    ));
                }
                if !passive.params.skip_under_construction {
                    errors.push(format!("{ctx}: skip_under_construction must be true"));
                }
                check_key_exists(
                    db,
                    passive.params.popup_text_key.as_str(),
                    &format!("{ctx}.passive.popup_text_key"),
                    errors,
                );
            }
        } else if science.mapped_power.is_some() || science.passive_effect.is_some() {
            errors.push(format!(
                "{ctx}: non-grantable science must not bind a power/passive"
            ));
        }
    }
    if grantable_total != 9 {
        errors.push(format!(
            "sciences.data: expected 9 grantable sciences, got {grantable_total}"
        ));
    }
    for (faction_name, faction) in &db.factions.factions {
        let expected = grantable_by_side
            .get(faction_name.as_str())
            .cloned()
            .unwrap_or_default();
        let actual: BTreeSet<&str> = faction
            .grantable_sciences
            .iter()
            .map(|s| s.as_str())
            .collect();
        let expected_set: BTreeSet<&str> = expected.iter().copied().collect();
        if actual != expected_set || actual.len() != faction.grantable_sciences.len() {
            errors.push(format!(
                "faction[{faction_name:?}]: grantable_sciences mismatch with sciences.data"
            ));
        }
        if actual.len() != 3 {
            errors.push(format!(
                "faction[{faction_name:?}]: expected 3 grantable sciences"
            ));
        }
        for science in &faction.grantable_sciences {
            match db.sciences.sciences.get(science.as_str()) {
                Some(science_def) => {
                    if !science_def.is_grantable
                        || science_def.faction_side.as_str() != faction_name.as_str()
                    {
                        errors.push(format!(
                            "faction[{faction_name:?}]: invalid grantable science {science:?}"
                        ));
                    }
                }
                None => errors.push(format!(
                    "faction[{faction_name:?}]: unknown grantable science {science:?}"
                )),
            }
        }
        for science in &faction.intrinsic_sciences {
            if !db.sciences.sciences.contains_key(science.as_str()) {
                errors.push(format!(
                    "faction[{faction_name:?}]: unknown intrinsic science {science:?}"
                ));
            }
        }
    }
}

fn check_powers(db: &GameDatabase, errors: &mut Vec<String>, mapped_names: &BTreeSet<String>) {
    let damage_types: BTreeSet<&str> = db.armors.damage_types.iter().map(String::as_str).collect();
    for (name, power) in &db.powers.powers {
        let ctx = format!("power[{name:?}]");
        if power.name != *name {
            errors.push(format!("{ctx}: name mismatch {:?}", power.name));
        }
        if power.enum_name.is_empty() || !power.enum_name.is_ascii() {
            errors.push(format!("{ctx}: invalid enum {:?}", power.enum_name));
        }
        if power.reload_ms < 0 || power.reload_ticks < 0 {
            errors.push(format!("{ctx}: negative reload"));
        }
        if ceil_ticks_ms(power.reload_ms) != Some(power.reload_ticks) {
            errors.push(format!(
                "{ctx}: reload_ticks {} != ceil({}ms)",
                power.reload_ticks, power.reload_ms
            ));
        }
        let _ = canonical_nonneg(&power.radius, &format!("{ctx}.radius"), errors);
        if !mapped_names.contains(power.cameo.as_str()) {
            errors.push(format!("{ctx}: unknown cameo {:?}", power.cameo));
        }
        check_key_exists(
            db,
            power.display_key.as_str(),
            &format!("{ctx}.display_key"),
            errors,
        );
        check_key_exists(
            db,
            power.desc_key.as_str(),
            &format!("{ctx}.desc_key"),
            errors,
        );
        if let Some(required) = &power.required_science {
            match db.sciences.sciences.get(required.as_str()) {
                Some(science) => {
                    if science.mapped_power.as_ref()
                        != Some(&crate::ids::PowerId::from(name.as_str()))
                    {
                        errors.push(format!(
                            "{ctx}: required_science {required:?} mapped_power mismatch"
                        ));
                    }
                }
                None => errors.push(format!("{ctx}: unknown required_science {required:?}")),
            }
        } else {
            match &power.provider_building {
                Some(_) => {}
                None => errors.push(format!(
                    "{ctx}: superweapon power missing provider_building"
                )),
            }
        }
        if let Some(provider) = &power.provider_building
            && !db.objects.objects.contains_key(provider.as_str())
        {
            errors.push(format!("{ctx}: unknown provider_building {provider:?}"));
        }
        check_power_params(power, &ctx, db, &damage_types, errors);
    }
    if db.powers.schedule_rules.airstrike_bombs.is_empty()
        || db.powers.schedule_rules.missile_impact_tick.is_empty()
        || db.powers.schedule_rules.periodic_pulses.is_empty()
        || db.powers.schedule_rules.salvo_spawn_ticks.is_empty()
        || db.powers.targeting_rules.citation.is_empty()
    {
        errors.push("powers.data: empty schedule/targeting rule text".to_string());
    }
    let power_enums: BTreeSet<&str> = db
        .powers
        .powers
        .values()
        .map(|power| power.enum_name.as_str())
        .collect();
    for enum_name in db
        .powers
        .targeting_rules
        .paradrop_reject_underwater_enums
        .iter()
        .chain(db.powers.targeting_rules.shroud_exempt_enums.iter())
    {
        if !power_enums.contains(enum_name.as_str()) {
            errors.push(format!(
                "powers.data.targeting_rules: unknown enum {enum_name:?}"
            ));
        }
    }
}

fn check_power_params(
    power: &crate::tables::PowerDef,
    ctx: &str,
    db: &GameDatabase,
    damage_types: &BTreeSet<&str>,
    errors: &mut Vec<String>,
) {
    let check_dt = |dt: &str, label: &str, errors: &mut Vec<String>| {
        if !damage_types.contains(dt) {
            errors.push(format!("{ctx}: unknown {label} damage type {dt:?}"));
        }
    };
    let check_dec = |raw: &str, label: &str, errors: &mut Vec<String>| {
        let _ = canonical_nonneg(raw, &format!("{ctx}.power_params.{label}"), errors);
    };
    let cursor_radius = plain_decimal_value(&power.radius);
    match &power.power_params {
        PowerParams::MissileStrike {
            blast_rings,
            damage_type,
            death_type,
            flight_ticks,
            knockback_impulse,
            launch_delay_ticks,
            scorch_fx,
            truthful_desc,
        } => {
            check_dt(damage_type.as_str(), "damage_type", errors);
            if blast_rings.is_empty()
                || *flight_ticks < 0
                || *launch_delay_ticks < 0
                || death_type.is_empty()
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid missile_strike params"));
            }
            check_dec(knockback_impulse, "knockback_impulse", errors);
            if !db.fx.fx_lists.contains_key(scorch_fx.as_str()) {
                errors.push(format!("{ctx}: unknown scorch_fx {scorch_fx:?}"));
            }
            for ring in blast_rings {
                if ring.delay_ticks < 0
                    || ring.max_damage < 0
                    || ring.min_damage < 0
                    || ring.min_damage > ring.max_damage
                {
                    errors.push(format!("{ctx}: invalid blast ring values"));
                }
                check_dec(&ring.inner_radius, "blast_ring.inner_radius", errors);
                check_dec(&ring.outer_radius, "blast_ring.outer_radius", errors);
                if let (Some(cursor), Some(inner), Some(outer)) = (
                    cursor_radius,
                    plain_decimal_value(&ring.inner_radius),
                    plain_decimal_value(&ring.outer_radius),
                ) {
                    if outer <= 0 || inner < 0 || inner >= outer {
                        errors.push(format!(
                            "{ctx}: blast ring radii must satisfy 0 <= inner < outer"
                        ));
                    }
                    if outer > cursor {
                        errors.push(format!("{ctx}: blast outer_radius exceeds cursor radius"));
                    }
                }
            }
        }
        PowerParams::Airstrike {
            bomb_interval_ticks,
            bombs_per_jet,
            damage,
            damage_radius,
            damage_type,
            death_type,
            jet_count,
            line_half_length,
            parallel_spacing,
            start_delay_ticks,
            truthful_desc,
        } => {
            check_dt(damage_type.as_str(), "damage_type", errors);
            if *bomb_interval_ticks <= 0
                || *bombs_per_jet < 2
                || *damage <= 0
                || *jet_count <= 0
                || *start_delay_ticks < 0
                || death_type.is_empty()
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid airstrike params"));
            }
            if !desc_contains_number(truthful_desc, *bombs_per_jet) {
                errors.push(format!(
                    "{ctx}: airstrike truthful_desc missing bombs_per_jet"
                ));
            }
            check_dec(damage_radius, "damage_radius", errors);
            check_dec(line_half_length, "line_half_length", errors);
            check_dec(parallel_spacing, "parallel_spacing", errors);
            if let (Some(cursor), Some(half), Some(dmg), Some(spacing)) = (
                cursor_radius,
                plain_decimal_value(line_half_length),
                plain_decimal_value(damage_radius),
                plain_decimal_value(parallel_spacing),
            ) && half + dmg + spacing > cursor
            {
                errors.push(format!(
                    "{ctx}: airstrike extent+radius+spacing exceeds cursor radius"
                ));
            }
        }
        PowerParams::SpawnOcl {
            drop_visual_ticks,
            formation_spread_radius,
            ocl,
            reject_underwater,
            truthful_desc,
        } => {
            let _ = reject_underwater;
            if *drop_visual_ticks < 0 || truthful_desc.is_empty() {
                errors.push(format!("{ctx}: invalid spawn_ocl params"));
            }
            check_dec(formation_spread_radius, "formation_spread_radius", errors);
            if !ocl.as_str().starts_with("OCL_") {
                errors.push(format!("{ctx}: invalid OCL reference {ocl:?}"));
            }
            if !db.ocl.ocls.contains_key(ocl.as_str()) {
                errors.push(format!("{ctx}: unknown OCL {ocl:?}"));
            }
            if let (Some(cursor), Some(spread)) =
                (cursor_radius, plain_decimal_value(formation_spread_radius))
                && spread > cursor
            {
                errors.push(format!(
                    "{ctx}: spawn_ocl formation spread exceeds cursor radius"
                ));
            }
        }
        PowerParams::AreaReveal {
            allow_target_in_shroud,
            duration_ticks,
            reveal_radius,
            truthful_desc,
        } => {
            let _ = allow_target_in_shroud;
            if *duration_ticks <= 0 || truthful_desc.is_empty() {
                errors.push(format!("{ctx}: invalid area_reveal params"));
            }
            check_dec(reveal_radius, "reveal_radius", errors);
            if let (Some(cursor), Some(reveal)) =
                (cursor_radius, plain_decimal_value(reveal_radius))
                && reveal != cursor
            {
                errors.push(format!(
                    "{ctx}: area_reveal reveal_radius must equal cursor radius"
                ));
            }
        }
        PowerParams::RepairZone {
            duration_ticks,
            heal_per_pulse,
            pulse_interval_ticks,
            radius,
            truthful_desc,
        } => {
            if *duration_ticks <= 0
                || *heal_per_pulse <= 0
                || *pulse_interval_ticks <= 0
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid repair_zone params"));
            }
            check_dec(radius, "radius", errors);
            if let (Some(cursor), Some(zone_radius)) = (cursor_radius, plain_decimal_value(radius))
                && zone_radius != cursor
            {
                errors.push(format!(
                    "{ctx}: repair_zone radius must equal cursor radius"
                ));
            }
            if *duration_ticks > 0 && *pulse_interval_ticks > 0 {
                if duration_ticks % pulse_interval_ticks != 0 {
                    errors.push(format!(
                        "{ctx}: repair_zone duration_ticks must be divisible by pulse_interval_ticks"
                    ));
                } else {
                    let pulses = duration_ticks / pulse_interval_ticks;
                    let total_heal = i128::from(pulses) * i128::from(*heal_per_pulse);
                    if total_heal != 400 {
                        errors.push(format!(
                            "{ctx}: repair_zone total heal {total_heal} must equal 400"
                        ));
                    }
                    if !desc_contains_number(truthful_desc, pulses)
                        || !truthful_desc.contains(&total_heal.to_string())
                    {
                        errors.push(format!(
                            "{ctx}: repair_zone truthful_desc missing pulse count/total heal"
                        ));
                    }
                }
            }
        }
        PowerParams::OrbitalBeam {
            beam_damage_radius,
            damage_per_pulse,
            damage_type,
            death_type,
            duration_ticks,
            knockback_impulse,
            pulse_interval_ticks,
            sweep_half_extent,
            truthful_desc,
            warmup_ticks,
        } => {
            check_dt(damage_type.as_str(), "damage_type", errors);
            if *damage_per_pulse <= 0
                || *duration_ticks <= 0
                || *pulse_interval_ticks <= 0
                || *warmup_ticks < 0
                || death_type.is_empty()
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid orbital_beam params"));
            }
            check_dec(beam_damage_radius, "beam_damage_radius", errors);
            check_dec(knockback_impulse, "knockback_impulse", errors);
            check_dec(sweep_half_extent, "sweep_half_extent", errors);
            if let (Some(cursor), Some(half), Some(beam_r)) = (
                cursor_radius,
                plain_decimal_value(sweep_half_extent),
                plain_decimal_value(beam_damage_radius),
            ) && half + beam_r > cursor
            {
                errors.push(format!(
                    "{ctx}: orbital_beam beam max sweep reach exceeds cursor radius"
                ));
            }
            if *duration_ticks > 0 && *pulse_interval_ticks > 0 {
                if duration_ticks % pulse_interval_ticks != 0 {
                    errors.push(format!(
                        "{ctx}: orbital_beam duration_ticks must be divisible by pulse_interval_ticks"
                    ));
                } else {
                    let pulses = duration_ticks / pulse_interval_ticks;
                    if !desc_contains_number(truthful_desc, pulses) {
                        errors.push(format!(
                            "{ctx}: orbital_beam truthful_desc missing pulse count {pulses}"
                        ));
                    }
                }
            }
        }
        PowerParams::RocketSalvo {
            damage,
            damage_type,
            death_type,
            hazard_damage_per_pulse,
            hazard_damage_type,
            hazard_duration_ticks,
            hazard_pulse_interval_ticks,
            hazard_radius,
            interval_ticks,
            leave_hazard,
            rocket_count,
            splash_radius,
            spread_radius,
            start_delay_ticks,
            truthful_desc,
        } => {
            check_dt(damage_type.as_str(), "damage_type", errors);
            check_dt(hazard_damage_type.as_str(), "hazard_damage_type", errors);
            let _ = leave_hazard;
            if *damage <= 0
                || *hazard_damage_per_pulse <= 0
                || *hazard_duration_ticks <= 0
                || *hazard_pulse_interval_ticks <= 0
                || *interval_ticks <= 0
                || *rocket_count <= 0
                || *start_delay_ticks < 0
                || death_type.is_empty()
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid rocket_salvo params"));
            }
            check_dec(hazard_radius, "hazard_radius", errors);
            check_dec(splash_radius, "splash_radius", errors);
            check_dec(spread_radius, "spread_radius", errors);
            if let (Some(cursor), Some(spread), Some(splash)) = (
                cursor_radius,
                plain_decimal_value(spread_radius),
                plain_decimal_value(splash_radius),
            ) && spread + splash > cursor
            {
                errors.push(format!(
                    "{ctx}: rocket_salvo spread+splash exceeds cursor radius"
                ));
            }
            if !desc_contains_number(truthful_desc, *rocket_count)
                || !desc_contains_number(truthful_desc, *interval_ticks)
            {
                errors.push(format!(
                    "{ctx}: rocket_salvo truthful_desc missing rocket_count/interval_ticks"
                ));
            }
        }
        PowerParams::ArtilleryBarrage {
            damage,
            damage_type,
            death_type,
            interval_ticks,
            shell_count,
            shell_flight_ticks,
            splash_radius,
            spread_radius,
            start_delay_ticks,
            truthful_desc,
        } => {
            check_dt(damage_type.as_str(), "damage_type", errors);
            if *damage <= 0
                || *interval_ticks <= 0
                || *shell_count <= 0
                || *shell_flight_ticks < 0
                || *start_delay_ticks < 0
                || death_type.is_empty()
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid artillery_barrage params"));
            }
            check_dec(splash_radius, "splash_radius", errors);
            check_dec(spread_radius, "spread_radius", errors);
            if let (Some(cursor), Some(spread), Some(splash)) = (
                cursor_radius,
                plain_decimal_value(spread_radius),
                plain_decimal_value(splash_radius),
            ) && spread + splash > cursor
            {
                errors.push(format!(
                    "{ctx}: artillery_barrage spread+splash exceeds cursor radius"
                ));
            }
            if !desc_contains_number(truthful_desc, *shell_count)
                || !desc_contains_number(truthful_desc, *interval_ticks)
            {
                errors.push(format!(
                    "{ctx}: artillery_barrage truthful_desc missing shell_count/interval_ticks"
                ));
            }
        }
        PowerParams::EmpPulse {
            delay_ticks,
            disabled_duration_ticks,
            effect_radius,
            relationship_filter,
            truthful_desc,
        } => {
            if *delay_ticks <= 0
                || *disabled_duration_ticks <= 0
                || relationship_filter != "ENEMIES"
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid emp_pulse params"));
            }
            check_dec(effect_radius, "effect_radius", errors);
            if let (Some(cursor), Some(effect)) =
                (cursor_radius, plain_decimal_value(effect_radius))
                && effect != cursor
            {
                errors.push(format!(
                    "{ctx}: emp_pulse effect_radius must equal cursor radius"
                ));
            }
        }
        PowerParams::Minefield {
            arm_ticks,
            blast_radius,
            damage,
            damage_type,
            detonation_inclusion_rule,
            emp_ticks,
            max_mine_site_radius,
            mine_count,
            trigger_radius,
            truthful_desc,
        } => {
            check_dt(damage_type.as_str(), "damage_type", errors);
            if *arm_ticks <= 0
                || *damage <= 0
                || *emp_ticks < 0
                || *mine_count <= 0
                || detonation_inclusion_rule.is_empty()
                || truthful_desc.is_empty()
            {
                errors.push(format!("{ctx}: invalid minefield params"));
            }
            check_dec(blast_radius, "blast_radius", errors);
            check_dec(max_mine_site_radius, "max_mine_site_radius", errors);
            check_dec(trigger_radius, "trigger_radius", errors);
            if let (Some(msite), Some(trigger), Some(blast)) = (
                plain_decimal_value(max_mine_site_radius),
                plain_decimal_value(trigger_radius),
                plain_decimal_value(blast_radius),
            ) {
                if msite <= 0 || trigger <= 0 || blast <= 0 {
                    errors.push(format!("{ctx}: minefield radii must be positive"));
                }
                if let Some(cursor) = cursor_radius
                    && msite + blast > cursor
                {
                    errors.push(format!(
                        "{ctx}: minefield max_mine_site_radius+blast_radius exceeds cursor radius"
                    ));
                }
            }
            if !desc_contains_number(truthful_desc, *mine_count) {
                errors.push(format!(
                    "{ctx}: minefield truthful_desc missing mine_count {mine_count}"
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Factions, AI profiles, gamedata, input defaults
// ---------------------------------------------------------------------------

fn check_factions(db: &GameDatabase, errors: &mut Vec<String>, mapped_names: &BTreeSet<String>) {
    let mut faction_keys = BTreeSet::new();
    for name in db.factions.factions.keys() {
        faction_keys.insert(name.as_str());
    }
    for expected in ["America", "China", "GLA"] {
        if !db.factions.factions.contains_key(expected) {
            errors.push(format!("factions.data: missing faction {expected:?}"));
        }
    }
    let mut default_values = Vec::new();
    let mut seen_money_values = BTreeSet::new();
    for (idx, choice) in db.factions.starting_money_choices.iter().enumerate() {
        let ctx = format!("starting_money_choices[{idx}]");
        if choice.value < 0 {
            errors.push(format!("{ctx}: negative value"));
        }
        if !seen_money_values.insert(choice.value) {
            errors.push(format!("{ctx}: duplicate value {}", choice.value));
        }
        if choice.default {
            default_values.push(choice.value);
        }
    }
    if default_values.len() != 1 {
        errors.push(format!(
            "factions.data: expected exactly 1 default starting money choice, got {}",
            default_values.len()
        ));
    } else if default_values.first().copied() != Some(db.factions.default_starting_money) {
        errors.push(format!(
            "factions.data: default_starting_money {} does not match default choice",
            db.factions.default_starting_money
        ));
    }
    let mut color_names = BTreeSet::new();
    for color in &db.factions.multiplayer_colors {
        let ctx = format!("multiplayer_color[{:?}]", color.name);
        if color.name.is_empty() || !color_names.insert(color.name.clone()) {
            errors.push(format!("{ctx}: empty/duplicate name"));
        }
        check_key_exists(
            db,
            color.tooltip_key.as_str(),
            &format!("{ctx}.tooltip_key"),
            errors,
        );
    }
    let settings = &db.factions.multiplayer_settings;
    if settings.max_beacons_per_player < 0
        || settings.start_countdown_seconds < 0
        || settings.start_countdown_seconds > 60
    {
        errors.push("multiplayer_settings: invalid numeric bounds".to_string());
    }
    let faction_templates: BTreeSet<&str> = db
        .factions
        .factions
        .values()
        .map(|faction| faction.template_name.as_str())
        .collect();
    let mut campaign_ids = BTreeSet::new();
    let mut mission_map_ids = BTreeSet::new();
    for campaign in &db.factions.campaigns {
        let ctx = format!("campaign[{:?}]", campaign.id);
        if campaign.id.is_empty() || !campaign_ids.insert(campaign.id.to_ascii_lowercase()) {
            errors.push(format!("{ctx}: empty/duplicate campaign id"));
        }
        if !matches!(campaign.id.as_str(), "USA" | "China" | "GLA") {
            errors.push(format!("{ctx}: campaign id must be USA/China/GLA"));
        }
        check_key_exists(
            db,
            campaign.name_key.as_str(),
            &format!("{ctx}.name_key"),
            errors,
        );
        if !faction_templates.contains(campaign.player_faction.as_str()) {
            errors.push(format!(
                "{ctx}: unknown player_faction {:?}",
                campaign.player_faction
            ));
        }
        if campaign.missions.is_empty() {
            errors.push(format!("{ctx}: no missions"));
        }
        let mut mission_ids = BTreeSet::new();
        for mission in &campaign.missions {
            let mctx = format!("{ctx}.mission[{:?}]", mission.id);
            if mission.id.is_empty() || !mission_ids.insert(mission.id.to_ascii_lowercase()) {
                errors.push(format!("{mctx}: empty/duplicate mission id"));
            }
            if !is_valid_plain_map_id(mission.map_id.as_str()) {
                errors.push(format!("{mctx}: invalid map_id {:?}", mission.map_id));
            }
            if !mission_map_ids.insert(mission.map_id.as_str().to_ascii_lowercase()) {
                errors.push(format!(
                    "{mctx}: duplicate campaign mission map_id {:?}",
                    mission.map_id
                ));
            }
            check_key_exists(
                db,
                mission.location_key.as_str(),
                &format!("{mctx}.location_key"),
                errors,
            );
            check_key_exists(
                db,
                mission.name_key.as_str(),
                &format!("{mctx}.name_key"),
                errors,
            );
            check_key_exists(
                db,
                mission.objective_key.as_str(),
                &format!("{mctx}.objective_key"),
                errors,
            );
            for key in &mission.unit_name_keys {
                check_key_exists(db, key.as_str(), &format!("{mctx}.unit_name_keys"), errors);
            }
        }
    }
    for (name, faction) in &db.factions.factions {
        let ctx = format!("faction[{name:?}]");
        if faction.side != *name {
            errors.push(format!("{ctx}: side {:?} mismatch", faction.side));
        }
        if faction.template_name.is_empty()
            || faction.display_name.is_empty()
            || faction.short_code.is_empty()
            || faction.skirmish_side.is_empty()
            || faction.voice_prefix.is_empty()
        {
            errors.push(format!("{ctx}: empty identity field"));
        }
        if faction.initial_science_purchase_points < 0 {
            errors.push(format!("{ctx}: negative initial_science_purchase_points"));
        }
        check_key_exists(
            db,
            faction.display_key.as_str(),
            &format!("{ctx}.display_key"),
            errors,
        );
        check_key_exists(
            db,
            faction.desc_key.as_str(),
            &format!("{ctx}.desc_key"),
            errors,
        );
        for (label, image) in [
            ("emblem_image", &faction.emblem_image),
            ("load_image", &faction.load_image),
            ("portrait_image", &faction.portrait_image),
            ("score_image", &faction.score_image),
        ] {
            if !mapped_names.contains(image.as_str()) {
                errors.push(format!("{ctx}: unknown {label} {image:?}"));
            }
        }
        for (label, obj_id) in [
            ("starting_building", &faction.starting_building),
            ("starting_unit", &faction.starting_unit),
            ("harvester", &faction.harvester),
            ("base_defense", &faction.base_defense),
            ("beacon", &faction.beacon),
            ("superweapon_building", &faction.superweapon_building),
        ] {
            if !db.objects.objects.contains_key(obj_id.as_str()) {
                errors.push(format!("{ctx}: unknown {label} {obj_id:?}"));
            }
        }
        if !db
            .powers
            .powers
            .contains_key(faction.superweapon_power.as_str())
        {
            errors.push(format!(
                "{ctx}: unknown superweapon_power {:?}",
                faction.superweapon_power
            ));
        }
        for science in &faction.intrinsic_sciences {
            if !db.sciences.sciences.contains_key(science.as_str()) {
                errors.push(format!("{ctx}: unknown intrinsic science {science:?}"));
            }
        }
        if faction.grantable_sciences.len() != 3 {
            errors.push(format!("{ctx}: expected 3 grantable_sciences"));
        }
        for science in &faction.grantable_sciences {
            if !db.sciences.sciences.contains_key(science.as_str()) {
                errors.push(format!("{ctx}: unknown grantable science {science:?}"));
            }
        }
    }
    let _ = faction_keys;
}

fn check_ai_profiles(db: &GameDatabase, errors: &mut Vec<String>) {
    let faction_keys: BTreeSet<&str> = db.factions.factions.keys().map(String::as_str).collect();
    let ai_keys: BTreeSet<&str> = db.ai_profiles.factions.keys().map(String::as_str).collect();
    if faction_keys != ai_keys {
        errors.push("ai_profiles.data.factions keys differ from factions.data".to_string());
    }
    for (key, value) in &db.ai_profiles.global {
        if key.is_empty() || value.is_empty() {
            errors.push("ai_profiles.data.global: empty key/value".to_string());
        }
    }
    for (side, ai) in &db.ai_profiles.factions {
        let ctx = format!("ai_profiles[{side:?}]");
        for entry in &ai.build_list {
            if !db.objects.objects.contains_key(entry.structure.as_str()) {
                errors.push(format!(
                    "{ctx}: unknown build_list structure {:?}",
                    entry.structure
                ));
            }
            let _ = canonical_decimal(&entry.x, &format!("{ctx}.build_list.x"), errors);
            let _ = canonical_decimal(&entry.y, &format!("{ctx}.build_list.y"), errors);
            if entry.rebuilds < 0 {
                errors.push(format!("{ctx}: negative rebuilds"));
            }
        }
        if !db
            .objects
            .objects
            .contains_key(ai.base_defense_structure.as_str())
        {
            errors.push(format!(
                "{ctx}: unknown base_defense_structure {:?}",
                ai.base_defense_structure
            ));
        }
        if !db.objects.objects.contains_key(ai.supply_building.as_str()) {
            errors.push(format!(
                "{ctx}: unknown supply_building {:?}",
                ai.supply_building
            ));
        }
        if !db.powers.powers.contains_key(ai.superweapon.as_str()) {
            errors.push(format!("{ctx}: unknown superweapon {:?}", ai.superweapon));
        }
        for power in &ai.general_powers {
            if !db.powers.powers.contains_key(power.as_str()) {
                errors.push(format!("{ctx}: unknown general_power {power:?}"));
            }
        }
        for science in &ai.skill_set {
            if !db.sciences.sciences.contains_key(science.as_str()) {
                errors.push(format!("{ctx}: unknown skill_set science {science:?}"));
            }
        }
        for upgrade in &ai.upgrade_priorities {
            if !db.upgrades.upgrades.contains_key(upgrade.as_str()) {
                errors.push(format!("{ctx}: unknown upgrade priority {upgrade:?}"));
            }
        }
        let g = &ai.resource_gatherers;
        if g.easy <= 0 || g.normal < g.easy || g.hard < g.normal {
            errors.push(format!(
                "{ctx}: resource_gatherers must be positive monotonic easy<=normal<=hard"
            ));
        }
        if ai.teams.is_empty() {
            errors.push(format!("{ctx}: no teams"));
        }
        let mut team_keys = BTreeSet::new();
        for team in &ai.teams {
            let tctx = format!("{ctx}.team[{:?}]", team.key);
            if team.key.is_empty() || !team_keys.insert(team.key.clone()) {
                errors.push(format!("{tctx}: empty/duplicate key"));
            }
            if let Some(path) = &team.path
                && !matches!(path.as_str(), "Center" | "Flank" | "Backdoor")
            {
                errors.push(format!("{tctx}: invalid path {path:?}"));
            }
            if team.delay_s < 0
                || team.max_instances <= 0
                || team.min_credits < 0
                || team.priority < 0
            {
                errors.push(format!("{tctx}: invalid numeric bounds"));
            }
            if !db.objects.objects.contains_key(team.prereq_obj.as_str()) {
                errors.push(format!("{tctx}: unknown prereq_obj {:?}", team.prereq_obj));
            }
            if team.units.is_empty() {
                errors.push(format!("{tctx}: no units"));
            }
            for unit in &team.units {
                if !db.objects.objects.contains_key(unit.template.as_str()) {
                    errors.push(format!("{tctx}: unknown unit template {:?}", unit.template));
                }
                if unit.min_count < 0 || unit.max_count < unit.min_count {
                    errors.push(format!("{tctx}: invalid unit counts"));
                }
            }
        }
    }
}

fn check_gamedata(db: &GameDatabase, errors: &mut Vec<String>) {
    let gd = &db.gamedata;
    if gd.timing.logic_ticks_per_second != 30 {
        errors.push(format!(
            "gamedata.timing.logic_ticks_per_second: expected 30, got {}",
            gd.timing.logic_ticks_per_second
        ));
    }
    if gd.partition_cell_size != "40" {
        errors.push(format!(
            "gamedata.partition_cell_size: expected '40', got {:?}",
            gd.partition_cell_size
        ));
    }
    let _ = canonical_positive(
        &gd.partition_cell_size,
        "gamedata.partition_cell_size",
        errors,
    );
    if gd.move_hint_name.is_empty() {
        errors.push("gamedata.move_hint_name: empty".to_string());
    }
    let cam = &gd.camera;
    for (label, raw) in [
        ("fov_deg", &cam.fov_deg),
        ("initial_height", &cam.initial_height),
        ("max_height", &cam.max_height),
        ("min_height", &cam.min_height),
        ("pitch_deg", &cam.pitch_deg),
        ("pitch_max_deg", &cam.pitch_max_deg),
        ("pitch_min_deg", &cam.pitch_min_deg),
        ("wheel_zoom_step", &cam.wheel_zoom_step),
        ("yaw_deg", &cam.yaw_deg),
    ] {
        let _ = canonical_nonneg(raw, &format!("gamedata.camera.{label}"), errors);
    }
    if cam.edge_scroll_px < 0 {
        errors.push("gamedata.camera.edge_scroll_px: negative".to_string());
    }
    let capture = &gd.capture;
    if capture.channel_ticks <= 0 {
        errors.push("gamedata.capture.channel_ticks: must be positive".to_string());
    }
    if !db
        .upgrades
        .upgrades
        .contains_key(capture.capture_requires_upgrade.as_str())
    {
        errors.push(format!(
            "gamedata.capture.capture_requires_upgrade: unknown {:?}",
            capture.capture_requires_upgrade
        ));
    }
    let _ = canonical_nonneg(
        &capture.queue_refund_percent,
        "gamedata.capture.queue_refund_percent",
        errors,
    );
    let _ = canonical_nonneg(
        &capture.range_padding,
        "gamedata.capture.range_padding",
        errors,
    );
    let con = &gd.construction;
    for (label, raw) in [
        ("allowed_height_variation", &con.allowed_height_variation),
        ("dozer_bored_radius_ai", &con.dozer_bored_radius_ai),
        ("dozer_bored_radius_human", &con.dozer_bored_radius_human),
        ("dozer_repair_rate_per_sec", &con.dozer_repair_rate_per_sec),
        ("min_dist_from_edge", &con.min_dist_from_edge),
    ] {
        let _ = canonical_nonneg(raw, &format!("gamedata.construction.{label}"), errors);
    }
    if con.dozer_bored_idle_ticks <= 0 {
        errors.push("gamedata.construction.dozer_bored_idle_ticks: must be positive".to_string());
    }
    let econ = &gd.economy;
    for (label, raw) in [
        ("cancel_refund_percentage", &econ.cancel_refund_percentage),
        ("low_energy_max_speed", &econ.low_energy_max_speed),
        ("low_energy_min_speed", &econ.low_energy_min_speed),
        (
            "low_energy_penalty_modifier",
            &econ.low_energy_penalty_modifier,
        ),
        ("multiple_factory", &econ.multiple_factory),
        ("sell_percentage", &econ.sell_percentage),
    ] {
        let _ = canonical_nonneg(raw, &format!("gamedata.economy.{label}"), errors);
    }
    if econ.max_production_queue <= 0
        || econ.max_production_queue > 9
        || econ.sell_duration_ticks <= 0
        || econ.supply_action_delay_ticks < 0
        || econ.supply_box_value <= 0
        || econ.supply_scan_distance <= 0
    {
        errors.push("gamedata.economy: invalid numeric bound".to_string());
    }
    if gd.ranks.is_empty() {
        errors.push("gamedata.ranks: empty".to_string());
    }
    let mut prev_skill = -1_i64;
    for (idx, rank) in gd.ranks.iter().enumerate() {
        let expected_level = i64::try_from(idx + 1).unwrap_or(i64::MAX);
        if rank.level != expected_level {
            errors.push(format!(
                "gamedata.ranks[{idx}]: expected level {expected_level}, got {}",
                rank.level
            ));
        }
        if rank.skill_points_needed < prev_skill {
            errors.push(format!(
                "gamedata.ranks[{idx}]: skill_points_needed must be non-decreasing"
            ));
        }
        prev_skill = rank.skill_points_needed;
        if rank.science_points_granted < 0 {
            errors.push(format!(
                "gamedata.ranks[{idx}]: negative science_points_granted"
            ));
        }
        check_key_exists(
            db,
            rank.rank_name_key.as_str(),
            &format!("gamedata.ranks[{idx}].rank_name_key"),
            errors,
        );
    }
    if gd.veterancy.cumulative_xp_thresholds.iter().any(|v| *v < 0)
        || gd.veterancy.cumulative_xp_thresholds.len() != 4
        || gd.veterancy.weapon_damage_mult_by_level.len() != 4
        || gd.veterancy.description.is_empty()
        || gd.veterancy.eligible.is_empty()
        || gd.veterancy.kill_xp_value_formula.is_empty()
    {
        errors.push("gamedata.veterancy: invalid structure/content".to_string());
    }
    for (idx, raw) in gd.veterancy.weapon_damage_mult_by_level.iter().enumerate() {
        let _ = canonical_positive(
            raw,
            &format!("gamedata.veterancy.weapon_damage_mult_by_level[{idx}]"),
            errors,
        );
    }
    for required_set in ["MORNING", "AFTERNOON", "EVENING", "NIGHT"] {
        match gd.water_sets.get(required_set) {
            Some(water) => {
                let _ = canonical_positive(
                    &water.sky_texels_per_unit,
                    &format!("gamedata.water_sets.{required_set}.sky_texels_per_unit"),
                    errors,
                );
                let _ = canonical_nonneg(
                    &water.u_scroll_per_ms,
                    &format!("gamedata.water_sets.{required_set}.u_scroll_per_ms"),
                    errors,
                );
                let _ = canonical_nonneg(
                    &water.v_scroll_per_ms,
                    &format!("gamedata.water_sets.{required_set}.v_scroll_per_ms"),
                    errors,
                );
                if water.water_repeat_count <= 0
                    || water.sky_texture.is_empty()
                    || water.water_texture.is_empty()
                {
                    errors.push(format!(
                        "gamedata.water_sets.{required_set}: invalid content"
                    ));
                }
            }
            None => errors.push(format!("gamedata.water_sets: missing {required_set}")),
        }
    }
    for required_lod in ["Low", "Medium", "High", "VeryHigh"] {
        if !gd.lod_presets.contains_key(required_lod) {
            errors.push(format!("gamedata.lod_presets: missing {required_lod}"));
        }
    }
    for (label, raw) in [
        ("snow_amplitude", &gd.weather.snow_amplitude),
        ("snow_box_density", &gd.weather.snow_box_density),
        ("snow_box_dimensions", &gd.weather.snow_box_dimensions),
        ("snow_frequency_scale_x", &gd.weather.snow_frequency_scale_x),
        ("snow_frequency_scale_y", &gd.weather.snow_frequency_scale_y),
        ("snow_quad_size", &gd.weather.snow_quad_size),
        ("snow_velocity", &gd.weather.snow_velocity),
    ] {
        let _ = canonical_nonneg(raw, &format!("gamedata.weather.{label}"), errors);
    }
    if gd.weather.snow_texture.is_empty() {
        errors.push("gamedata.weather.snow_texture: empty".to_string());
    }
    if gd.skirmish_defaults.default_starting_cash != db.factions.default_starting_money {
        errors.push("gamedata.skirmish_defaults.default_starting_cash mismatch".to_string());
    }
    let credits = &gd.credits;
    if credits.lines.is_empty() || credits.scroll_rate <= 0 || credits.scroll_rate_every_frames <= 0
    {
        errors.push("gamedata.credits: invalid content".to_string());
    }
    for (idx, line) in credits.lines.iter().enumerate() {
        if !matches!(
            line.style.as_str(),
            "TITLE" | "MINORTITLE" | "NORMAL" | "BLANK"
        ) {
            errors.push(format!(
                "gamedata.credits.lines[{idx}]: invalid style {:?}",
                line.style
            ));
        }
    }
    if gd.player_kill_xp.conditions.is_empty() || gd.player_kill_xp.formula.is_empty() {
        errors.push("gamedata.player_kill_xp: empty text".to_string());
    }
}

fn check_input_defaults(db: &GameDatabase, errors: &mut Vec<String>) {
    let input = &db.input_defaults;
    if input.actions.is_empty() {
        errors.push("input_defaults.actions: empty".to_string());
    }
    if input.double_click_ms < 0
        || input.drag_tolerance_3d < 0
        || input.drag_tolerance_ms < 0
        || input.drag_tolerance_px < 0
    {
        errors.push("input_defaults: negative tolerance field".to_string());
    }
    if input.prefer_selection_modifier.is_empty() {
        errors.push("input_defaults.prefer_selection_modifier: empty".to_string());
    }
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    for (action_name, bindings) in &input.actions {
        if bindings.is_empty() {
            errors.push(format!(
                "input_defaults action {action_name:?} has zero bindings"
            ));
        }
        for binding in bindings {
            if binding.key.trim().is_empty() {
                errors.push(format!(
                    "input_defaults action {action_name:?} has empty key"
                ));
            }
            let combo = (
                binding.key.trim().to_ascii_uppercase(),
                canonical_mods(&binding.mods),
            );
            if let Some(previous) = seen.get(&combo) {
                errors.push(format!(
                    "input_defaults: duplicate binding {combo:?} in {previous:?} and {action_name:?}"
                ));
            } else {
                seen.insert(combo, action_name.clone());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Maps & map manifest
// ---------------------------------------------------------------------------

fn expected_map_name(id: &str) -> Option<&'static str> {
    EXPECTED_MAP_NAMES
        .iter()
        .find(|(map_id, _)| *map_id == id)
        .map(|(_, name)| *name)
}

fn terrain_texture_for(class_name: &str) -> Option<&'static str> {
    TERRAIN_TEXTURES
        .iter()
        .find(|(name, _)| *name == class_name)
        .map(|(_, texture)| *texture)
}

fn check_maps(db: &GameDatabase, errors: &mut Vec<String>) {
    let mutual_keys: BTreeSet<&str> = db.maps.keys().map(String::as_str).collect();
    let expected_keys: BTreeSet<&str> = EXPECTED_MAP_IDS.into_iter().collect();
    if mutual_keys != expected_keys {
        errors.push("maps: loaded map id set mismatch".to_string());
    }
    for id in EXPECTED_MAP_IDS {
        match db.maps.get(id) {
            Some(map) => check_map(db, id, map, errors),
            None => errors.push(format!("maps: missing map {id:?}")),
        }
    }
    let camp = db.maps.values().filter(|m| m.is_campaign).count();
    let mp = db.maps.values().filter(|m| m.is_multiplayer).count();
    let shell = db.maps.values().filter(|m| m.is_shell_map).count();
    if (camp, mp, shell) != (3, 5, 1) {
        errors.push(format!(
            "maps classification mismatch: campaign={camp}, mp={mp}, shell={shell}"
        ));
    }
    check_maps_manifest(db, errors);
    // Campaign mission map ids must resolve to campaign maps.
    for campaign in &db.factions.campaigns {
        for mission in &campaign.missions {
            let map = db
                .maps
                .values()
                .find(|map| map_id_matches_mission(map, mission.map_id.as_str()));
            match map {
                Some(map) => {
                    if !map.is_campaign {
                        errors.push(format!(
                            "campaign {} mission {:?}: map {} is not a campaign map",
                            campaign.id, mission.id, map.id
                        ));
                    }
                }
                None => errors.push(format!(
                    "campaign {} mission {:?}: unknown map_id {:?}",
                    campaign.id, mission.id, mission.map_id
                )),
            }
        }
    }
}

fn map_id_matches_mission(map: &MapData, mission_map_id: &str) -> bool {
    map.id == mission_map_id || map.name == mission_map_id
}

fn check_map(db: &GameDatabase, map_id: &str, map: &MapData, errors: &mut Vec<String>) {
    let ctx = format!("map[{map_id:?}]");
    if map.schema_version != 1 {
        errors.push(format!(
            "{ctx}: unsupported schema_version {}",
            map.schema_version
        ));
    }
    if !is_canonical_stem(&map.id) || !EXPECTED_MAP_IDS.contains(&map.id.as_str()) {
        errors.push(format!("{ctx}: non-canonical map id {:?}", map.id));
    }
    if map.id != map_id {
        errors.push(format!("{ctx}: id {:?} != key {map_id:?}", map.id));
    }
    match expected_map_name(map_id) {
        Some(expected) if map.name == expected && map.name.is_ascii() => {}
        _ => errors.push(format!("{ctx}: name {:?} does not match map id", map.name)),
    }
    if map.display_key.as_str() != format!("MAP:{}", map.name) {
        errors.push(format!("{ctx}: invalid display_key {:?}", map.display_key));
    }
    check_key_exists(
        db,
        map.display_key.as_str(),
        &format!("{ctx}.display_key"),
        errors,
    );
    check_trademark_text(&map.name, &format!("{ctx}.name"), errors);
    check_trademark_text(
        map.display_key.as_str(),
        &format!("{ctx}.display_key"),
        errors,
    );
    if map.world_name.is_empty()
        || !map.world_name.is_ascii()
        || map.world_name.chars().any(|c| (c as u32) < 32)
    {
        errors.push(format!("{ctx}: invalid world_name {:?}", map.world_name));
    }
    check_trademark_text(&map.world_name, &format!("{ctx}.world_name"), errors);
    if map.is_campaign != map_id.starts_with("campaign_") {
        errors.push(format!("{ctx}: is_campaign flag mismatch"));
    }
    if map.is_shell_map != (map_id == "shellmapliberatedcommander") {
        errors.push(format!("{ctx}: is_shell_map flag mismatch"));
    }
    if map.is_multiplayer != (!(map.is_campaign || map.is_shell_map)) {
        errors.push(format!("{ctx}: is_multiplayer flag mismatch"));
    }
    if !matches!(map.num_players, 2 | 4 | 6) {
        errors.push(format!("{ctx}: invalid num_players {}", map.num_players));
    }
    if map.playable_width < 1
        || map.playable_width > MAX_MAP_DIM
        || map.playable_height < 1
        || map.playable_height > MAX_MAP_DIM
        || map.border < 0
        || map.border > MAX_MAP_DIM
        || map.width != map.playable_width + 2 * map.border
        || map.height != map.playable_height + 2 * map.border
        || map.width > MAX_MAP_DIM
        || map.height > MAX_MAP_DIM
        || map.width * map.height > MAX_MAP_CELLS
    {
        errors.push(format!("{ctx}: invalid grid dimensions"));
    }
    let cells = map.width.saturating_mul(map.height);
    if i64::try_from(map.heights.len()).ok() != Some(cells) {
        errors.push(format!(
            "{ctx}: heights length {} != {cells}",
            map.heights.len()
        ));
    }
    if i64::try_from(map.tile_class_index.len()).ok() != Some(cells) {
        errors.push(format!(
            "{ctx}: tile_class_index length {} != {cells}",
            map.tile_class_index.len()
        ));
    }
    if map.tile_class_index.iter().any(|c| *c >= 3) {
        errors.push(format!("{ctx}: tile_class_index out of range"));
    }
    if map.height_scale != "0.625" || map.world_xy_factor != "10" {
        errors.push(format!("{ctx}: invalid height_scale/world_xy_factor"));
    }
    if map.terrain_classes.len() != 3 {
        errors.push(format!("{ctx}: expected 3 terrain classes"));
    }
    let mut expected_first = 0_i64;
    let mut seen_classes = BTreeSet::new();
    for (idx, tc) in map.terrain_classes.iter().enumerate() {
        let tctx = format!("{ctx}.terrain_classes[{idx}]");
        if !seen_classes.insert(tc.name.clone()) {
            errors.push(format!("{tctx}: duplicate terrain class {:?}", tc.name));
        }
        match terrain_texture_for(&tc.name) {
            Some(expected) if tc.texture == expected => {}
            _ => errors.push(format!(
                "{tctx}: invalid terrain class/texture {:?} -> {:?}",
                tc.name, tc.texture
            )),
        }
        if tc.first_tile != expected_first
            || tc.width < 1
            || tc.width > 16
            || tc.num_tiles != tc.width * tc.width
        {
            errors.push(format!("{tctx}: malformed tile interval"));
        }
        expected_first = tc.first_tile.saturating_add(tc.num_tiles);
    }
    if !matches!(map.weather.as_str(), "NORMAL" | "SNOW") {
        errors.push(format!("{ctx}: invalid weather {:?}", map.weather));
    }
    if !(1..=4).contains(&map.time_of_day) {
        errors.push(format!("{ctx}: invalid time_of_day {}", map.time_of_day));
    }
    if map.lighting.times_of_day.len() != 4 {
        errors.push(format!("{ctx}: lighting must have 4 times_of_day entries"));
    }
    for (idx, set) in map.lighting.times_of_day.iter().enumerate() {
        check_light_set(set, &format!("{ctx}.lighting.times_of_day[{idx}]"), errors);
    }

    let mut trigger_names = BTreeSet::new();
    let mut trigger_ids = BTreeSet::new();
    for (idx, water) in map.water_polygons.iter().enumerate() {
        let wctx = format!("{ctx}.water_polygons[{idx}]");
        check_water_polygon(water, &wctx, errors);
        if !trigger_names.insert(water.name.clone()) {
            errors.push(format!("{wctx}: duplicate trigger name"));
        }
        if !trigger_ids.insert(water.trigger_id) {
            errors.push(format!("{wctx}: duplicate trigger_id"));
        }
    }
    for (idx, perimeter) in map.perimeter_triggers.iter().enumerate() {
        let pctx = format!("{ctx}.perimeter_triggers[{idx}]");
        check_perimeter_trigger(perimeter, &pctx, errors);
        if !trigger_names.insert(perimeter.name.clone()) {
            errors.push(format!("{pctx}: duplicate trigger name"));
        }
        if !trigger_ids.insert(perimeter.trigger_id) {
            errors.push(format!("{pctx}: duplicate trigger_id"));
        }
    }
    let max_player = map
        .perimeter_triggers
        .iter()
        .map(|p| p.player)
        .max()
        .unwrap_or(0);
    if !(map.num_players..=6).contains(&max_player) {
        errors.push(format!(
            "{ctx}: invalid perimeter player range 1..{max_player}"
        ));
    } else {
        let expected_pairs: Vec<(i64, &str)> = (1..=max_player)
            .flat_map(|player| [(player, "inner"), (player, "outer")])
            .collect();
        let actual_pairs: Vec<(i64, &str)> = map
            .perimeter_triggers
            .iter()
            .map(|p| (p.player, p.kind.as_str()))
            .collect();
        if actual_pairs != expected_pairs {
            errors.push(format!(
                "{ctx}: perimeter triggers must cover players 1..{max_player} in order"
            ));
        }
    }

    if map.objects.is_empty() {
        errors.push(format!("{ctx}: no map objects"));
    }
    for (idx, obj) in map.objects.iter().enumerate() {
        check_map_object(db, obj, &format!("{ctx}.objects[{idx}]"), errors);
    }

    check_map_waypoints(map, &ctx, errors);
    check_map_positions(db, map, &ctx, errors);
}

fn check_light_spec(spec: &LightSpecDef, ctx: &str, errors: &mut Vec<String>) {
    for (label, arr) in [
        ("ambient", &spec.ambient),
        ("diffuse", &spec.diffuse),
        ("light_pos", &spec.light_pos),
    ] {
        for (idx, raw) in arr.iter().enumerate() {
            let _ =
                strict_map_decimal(raw, MAX_LIGHT_ABS, &format!("{ctx}.{label}[{idx}]"), errors);
        }
    }
}

fn check_light_set(set: &MapLightSetDef, ctx: &str, errors: &mut Vec<String>) {
    for (label, spec) in [
        ("terrain_main", &set.terrain_main),
        ("object_main", &set.object_main),
        ("object_1", &set.object_1),
        ("object_2", &set.object_2),
        ("terrain_1", &set.terrain_1),
        ("terrain_2", &set.terrain_2),
    ] {
        check_light_spec(spec, &format!("{ctx}.{label}"), errors);
    }
}

fn check_points(points: &[[i64; 3]], ctx: &str, errors: &mut Vec<String>) {
    if points.len() < 3 {
        errors.push(format!("{ctx}: polygon requires at least 3 points"));
    }
    for (idx, point) in points.iter().enumerate() {
        if point
            .iter()
            .any(|v| *v < -MAX_COORD_ABS || *v > MAX_COORD_ABS)
        {
            errors.push(format!("{ctx}[{idx}]: point coordinate out of bounds"));
        }
    }
}

fn check_water_polygon(water: &WaterPolygonDef, ctx: &str, errors: &mut Vec<String>) {
    if water.name.is_empty() || contains_nul(&water.name) {
        errors.push(format!("{ctx}: invalid name {:?}", water.name));
    }
    if contains_nul(&water.layer_name) {
        errors.push(format!("{ctx}: embedded NUL in layer_name"));
    }
    check_trademark_text(&water.name, &format!("{ctx}.name"), errors);
    check_trademark_text(&water.layer_name, &format!("{ctx}.layer_name"), errors);
    if !(1..=MAX_INT32).contains(&water.trigger_id) {
        errors.push(format!("{ctx}: trigger_id out of range"));
    }
    if !(0..=MAX_INT32).contains(&water.river_start) {
        errors.push(format!("{ctx}: river_start out of range"));
    }
    check_points(&water.points, &format!("{ctx}.points"), errors);
    let max_z = water.points.iter().map(|p| p[2]).max().unwrap_or(0);
    let expected_surface = max_z.to_string();
    if water.surface_z != expected_surface {
        errors.push(format!(
            "{ctx}: surface_z {:?} != max z {:?}",
            water.surface_z, expected_surface
        ));
    }
    let _ = strict_map_decimal(
        &water.surface_z,
        MAX_COORD_ABS,
        &format!("{ctx}.surface_z"),
        errors,
    );
}

fn check_perimeter_trigger(perimeter: &PerimeterTriggerDef, ctx: &str, errors: &mut Vec<String>) {
    if !(1..=6).contains(&perimeter.player) {
        errors.push(format!("{ctx}: player out of range"));
    }
    if !matches!(perimeter.kind.as_str(), "inner" | "outer") {
        errors.push(format!("{ctx}: invalid kind {:?}", perimeter.kind));
    }
    let expected_name = format!(
        "{}Perimeter{}",
        if perimeter.kind == "inner" {
            "Inner"
        } else {
            "Outer"
        },
        perimeter.player
    );
    if perimeter.name != expected_name {
        errors.push(format!(
            "{ctx}: name {:?} != {expected_name:?}",
            perimeter.name
        ));
    }
    check_trademark_text(&perimeter.name, &format!("{ctx}.name"), errors);
    if !(1..=MAX_INT32).contains(&perimeter.trigger_id) {
        errors.push(format!("{ctx}: trigger_id out of range"));
    }
    check_points(&perimeter.points, &format!("{ctx}.points"), errors);
}

fn check_map_object(db: &GameDatabase, obj: &MapObjectDef, ctx: &str, errors: &mut Vec<String>) {
    match db.objects.objects.get(obj.template.as_str()) {
        Some(template) => {
            if template.category == "abstract_default"
                || obj.template.as_str() == "DefaultThingTemplate"
            {
                errors.push(format!("{ctx}: unspawnable template {:?}", obj.template));
            }
        }
        None => errors.push(format!("{ctx}: unknown object template {:?}", obj.template)),
    }
    for (axis, raw) in [
        ("x", &obj.x),
        ("y", &obj.y),
        ("z", &obj.z),
        ("angle", &obj.angle),
    ] {
        let _ = strict_map_decimal(raw, MAX_COORD_ABS, &format!("{ctx}.{axis}"), errors);
    }
    if obj.owner.is_empty() || contains_nul(&obj.owner) {
        errors.push(format!("{ctx}: invalid owner"));
    }
    check_trademark_text(obj.template.as_str(), &format!("{ctx}.template"), errors);
    check_trademark_text(&obj.owner, &format!("{ctx}.owner"), errors);
    for (key, value) in &obj.properties {
        if contains_nul(key) || contains_nul(value) {
            errors.push(format!("{ctx}: embedded NUL in properties"));
        }
        check_trademark_text(key, &format!("{ctx}.properties.key"), errors);
        check_trademark_text(value, &format!("{ctx}.properties[{key:?}]"), errors);
    }
    if obj.properties.contains_key("originalOwner") {
        errors.push(format!(
            "{ctx}: properties must not duplicate originalOwner"
        ));
    }
}

fn check_map_waypoints(map: &MapData, ctx: &str, errors: &mut Vec<String>) {
    if map.waypoints.is_empty() {
        errors.push(format!("{ctx}: no waypoints"));
    }
    let mut by_id: BTreeMap<i64, &crate::maps::WaypointDef> = BTreeMap::new();
    let mut by_name: BTreeMap<String, &crate::maps::WaypointDef> = BTreeMap::new();
    let mut prev_id = 0_i64;
    for (idx, wp) in map.waypoints.iter().enumerate() {
        let wctx = format!("{ctx}.waypoints[{idx}]");
        if wp.id <= prev_id || !(1..=MAX_INT32).contains(&wp.id) {
            errors.push(format!(
                "{wctx}: waypoints must be sorted by strictly increasing positive id"
            ));
        }
        prev_id = wp.id;
        if by_id.insert(wp.id, wp).is_some() {
            errors.push(format!("{wctx}: duplicate waypoint id {}", wp.id));
        }
        if wp.name.is_empty()
            || contains_nul(&wp.name)
            || by_name.insert(wp.name.clone(), wp).is_some()
        {
            errors.push(format!(
                "{wctx}: empty/duplicate waypoint name {:?}",
                wp.name
            ));
        }
        check_trademark_text(&wp.name, &format!("{wctx}.name"), errors);
        for (axis, raw) in [("x", &wp.x), ("y", &wp.y), ("z", &wp.z)] {
            let _ = strict_map_decimal(raw, MAX_COORD_ABS, &format!("{wctx}.{axis}"), errors);
        }
        if wp.path_labels.len() > 3
            || wp
                .path_labels
                .iter()
                .any(|label| label.is_empty() || contains_nul(label))
        {
            errors.push(format!("{wctx}: invalid path_labels"));
        }
        for label in &wp.path_labels {
            check_trademark_text(label, &format!("{wctx}.path_labels"), errors);
        }
        let mut prev_link = -1_i64;
        for (l_idx, link) in wp.links.iter().enumerate() {
            if *link <= prev_link || !(1..=MAX_INT32).contains(link) {
                errors.push(format!(
                    "{wctx}.links[{l_idx}]: links must be sorted unique positive ints"
                ));
            }
            prev_link = *link;
            if *link == wp.id {
                errors.push(format!("{wctx}: self waypoint link"));
            }
        }
    }
    for wp in &map.waypoints {
        for link in &wp.links {
            match by_id.get(link) {
                Some(target) => {
                    if target.links.binary_search(&wp.id).is_err() {
                        errors.push(format!(
                            "{ctx}: asymmetric waypoint link {} <-> {}",
                            wp.id, link
                        ));
                    }
                }
                None => errors.push(format!(
                    "{ctx}: waypoint {} links to unknown id {}",
                    wp.id, link
                )),
            }
        }
    }
    match i64::try_from(map.player_starts.len()).ok() {
        Some(len) if len == map.num_players => {}
        _ => errors.push(format!(
            "{ctx}: player_starts length {} != num_players {}",
            map.player_starts.len(),
            map.num_players
        )),
    }
    for (idx, start) in map.player_starts.iter().enumerate() {
        let sctx = format!("{ctx}.player_starts[{idx}]");
        let expected_player = i64::try_from(idx + 1).unwrap_or(i64::MAX);
        if start.player != expected_player {
            errors.push(format!(
                "{sctx}: player {} != expected {expected_player}",
                start.player
            ));
        }
        let expected_name = format!("Player_{}_Start", start.player);
        if start.name != expected_name {
            errors.push(format!(
                "{sctx}: name {:?} != {expected_name:?}",
                start.name
            ));
        }
        match by_name.get(&start.name) {
            Some(wp) => {
                if start.x != wp.x || start.y != wp.y || start.z != wp.z {
                    errors.push(format!("{sctx}: coordinates do not match waypoint"));
                }
            }
            None => errors.push(format!("{sctx}: missing waypoint {:?}", start.name)),
        }
        for (axis, raw) in [("x", &start.x), ("y", &start.y), ("z", &start.z)] {
            let _ = strict_map_decimal(raw, MAX_COORD_ABS, &format!("{sctx}.{axis}"), errors);
        }
    }
    if map.initial_camera.name != "InitialCameraPosition" {
        errors.push(format!("{ctx}: invalid initial_camera name"));
    }
    match by_name.get("InitialCameraPosition") {
        Some(wp) => {
            if map.initial_camera.x != wp.x
                || map.initial_camera.y != wp.y
                || map.initial_camera.z != wp.z
            {
                errors.push(format!("{ctx}: initial_camera does not match waypoint"));
            }
        }
        None => errors.push(format!("{ctx}: missing InitialCameraPosition waypoint")),
    }
    for (axis, raw) in [
        ("x", &map.initial_camera.x),
        ("y", &map.initial_camera.y),
        ("z", &map.initial_camera.z),
    ] {
        let _ = strict_map_decimal(
            raw,
            MAX_COORD_ABS,
            &format!("{ctx}.initial_camera.{axis}"),
            errors,
        );
    }
}

fn check_map_positions(db: &GameDatabase, map: &MapData, ctx: &str, errors: &mut Vec<String>) {
    let _ = db;
    let expected_tech: Vec<(&str, &str, &str, &str)> = map
        .objects
        .iter()
        .filter(|o| TECH_TEMPLATES.contains(&o.template.as_str()))
        .map(|o| {
            (
                o.template.as_str(),
                o.x.as_str(),
                o.y.as_str(),
                o.z.as_str(),
            )
        })
        .collect();
    let expected_supply: Vec<(&str, &str, &str, &str)> = map
        .objects
        .iter()
        .filter(|o| o.template.as_str() == SUPPLY_TEMPLATE)
        .map(|o| {
            (
                o.template.as_str(),
                o.x.as_str(),
                o.y.as_str(),
                o.z.as_str(),
            )
        })
        .collect();
    for (label, positions, expected, allowed) in [
        (
            "tech_positions",
            &map.tech_positions,
            expected_tech,
            &TECH_TEMPLATES[..],
        ),
        (
            "supply_positions",
            &map.supply_positions,
            expected_supply,
            &[SUPPLY_TEMPLATE][..],
        ),
    ] {
        let actual: Vec<(&str, &str, &str, &str)> = positions
            .iter()
            .map(|p| {
                (
                    p.template.as_str(),
                    p.x.as_str(),
                    p.y.as_str(),
                    p.z.as_str(),
                )
            })
            .collect();
        if actual != expected {
            errors.push(format!("{ctx}.{label}: positions do not match map objects"));
        }
        for (idx, pos) in positions.iter().enumerate() {
            let pctx = format!("{ctx}.{label}[{idx}]");
            if !allowed.contains(&pos.template.as_str()) {
                errors.push(format!("{pctx}: unexpected template {:?}", pos.template));
            }
            for (axis, raw) in [("x", &pos.x), ("y", &pos.y), ("z", &pos.z)] {
                let _ = strict_map_decimal(raw, MAX_COORD_ABS, &format!("{pctx}.{axis}"), errors);
            }
        }
    }
}

fn check_maps_manifest(db: &GameDatabase, errors: &mut Vec<String>) {
    let mut prev_id = String::new();
    let mut seen = BTreeSet::new();
    for (idx, entry) in db.maps_manifest.maps.iter().enumerate() {
        let ctx = format!("maps_manifest.maps[{idx}]");
        check_manifest_entry(entry, &ctx, errors);
        if idx > 0 && entry.id <= prev_id {
            errors.push(format!("{ctx}: entries must be sorted by id ascending"));
        }
        prev_id = entry.id.clone();
        if !seen.insert(entry.id.clone()) {
            errors.push(format!("{ctx}: duplicate map id {:?}", entry.id));
        }
        let Some(map) = db.maps.get(&entry.id) else {
            errors.push(format!("{ctx}: map payload {:?} missing", entry.id));
            continue;
        };
        if entry.name != map.name
            || entry.display_key.as_str() != map.display_key.as_str()
            || entry.num_players != map.num_players
            || entry.is_multiplayer != map.is_multiplayer
            || entry.is_campaign != map.is_campaign
            || entry.is_shell_map != map.is_shell_map
            || entry.width != map.width
            || entry.height != map.height
            || entry.playable_width != map.playable_width
            || entry.playable_height != map.playable_height
        {
            errors.push(format!("{ctx}: fields do not match map payload"));
        }
    }
    if seen.len() != db.maps.len() || seen.iter().any(|id| !db.maps.contains_key(id.as_str())) {
        errors.push("maps_manifest: entry ids do not match loaded maps".to_string());
    }
}

fn check_manifest_entry(entry: &MapManifestEntry, ctx: &str, errors: &mut Vec<String>) {
    if !EXPECTED_MAP_IDS.contains(&entry.id.as_str()) {
        errors.push(format!("{ctx}: unknown map id {:?}", entry.id));
    }
    if !matches!(entry.num_players, 2 | 4 | 6) {
        errors.push(format!("{ctx}: invalid num_players {}", entry.num_players));
    }
    if entry.width <= 0
        || entry.height <= 0
        || entry.playable_width <= 0
        || entry.playable_height <= 0
    {
        errors.push(format!("{ctx}: non-positive dimensions"));
    }
    for (field, value, expected) in [
        (
            "data_path",
            &entry.data_path,
            format!("maps/{}.data", entry.id),
        ),
        (
            "preview_path",
            &entry.preview_path,
            format!("maps/{}/preview.png", entry.id),
        ),
        (
            "minimap_path",
            &entry.minimap_path,
            format!("maps/{}/minimap.png", entry.id),
        ),
    ] {
        if *value != expected {
            errors.push(format!("{ctx}.{field}: {value:?} != {expected:?}"));
        }
    }
    for (field, value) in [
        ("data_sha256", &entry.data_sha256),
        ("preview_sha256", &entry.preview_sha256),
        ("minimap_sha256", &entry.minimap_sha256),
    ] {
        if !is_lower_hex64(value) {
            errors.push(format!("{ctx}.{field}: invalid sha256 hex digest"));
        }
    }
    if entry.name.is_empty()
        || entry.display_key.as_str().is_empty()
        || contains_nul(&entry.name)
        || contains_nul(entry.display_key.as_str())
    {
        errors.push(format!("{ctx}: invalid name/display_key"));
    }
    check_trademark_text(&entry.name, &format!("{ctx}.name"), errors);
    check_trademark_text(
        entry.display_key.as_str(),
        &format!("{ctx}.display_key"),
        errors,
    );
}
