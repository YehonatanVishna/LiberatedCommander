// SPDX-License-Identifier: GPL-3.0-or-later
//! Godot `DataCatalog` node: loads and validates all `.data` files through `FileAccess`.

use std::collections::BTreeSet;

use godot::classes::file_access::ModeFlags;
use godot::classes::{FileAccess, INode, Node};
use godot::prelude::*;
use lc_data::{GameDatabase, MAX_DATA_FILE_BYTES, load_database_with};
use serde_json::{Value, json};

#[derive(GodotClass)]
#[class(base=Node)]
pub struct DataCatalog {
    db: Option<GameDatabase>,
    last_error: String,
    base: Base<Node>,
}

#[godot_api]
impl INode for DataCatalog {
    fn init(base: Base<Node>) -> Self {
        Self {
            db: None,
            last_error: String::new(),
            base,
        }
    }
}

fn read_data_file(data_root: &str, relative_path: &str) -> Result<Vec<u8>, String> {
    let path = if data_root.is_empty() || data_root.ends_with('/') {
        format!("{data_root}{relative_path}")
    } else {
        format!("{data_root}/{relative_path}")
    };
    let Some(mut file) = FileAccess::open(&path, ModeFlags::READ) else {
        return Err(format!("cannot open {path}"));
    };
    if !file.is_open() {
        return Err(format!("file is not open: {path}"));
    }
    let length = file.get_length();
    let max_len = u64::try_from(MAX_DATA_FILE_BYTES).unwrap_or(u64::MAX);
    if length > max_len {
        return Err(format!("file too large: {path} ({length} bytes)"));
    }
    let Ok(length_i64) = i64::try_from(length) else {
        return Err(format!("file length overflow: {path}"));
    };
    let bytes = file.get_buffer(length_i64).to_vec();
    let Ok(expected_len) = usize::try_from(length) else {
        return Err(format!("file length overflow: {path}"));
    };
    if bytes.len() != expected_len {
        return Err(format!(
            "short read for {path}: expected {expected_len}, got {}",
            bytes.len()
        ));
    }
    Ok(bytes)
}

fn error_payload(message: &str) -> String {
    json!({ "ok": false, "error": message }).to_string()
}

fn gate_manifest(db: &GameDatabase) -> Result<Value, String> {
    let models = db
        .gate_sample_models()
        .ok_or_else(|| "gate sample models missing from database".to_string())?;
    let wav = db
        .audio_events
        .sound_effects
        .get("sfx_cannon_heavy")
        .and_then(|event| event.files.first())
        .cloned()
        .ok_or_else(|| "sfx_cannon_heavy audio file missing".to_string())?;
    let mp3 = db
        .audio_events
        .music
        .get("Coalition_Ambient_01")
        .map(|track| track.file.clone())
        .ok_or_else(|| "Coalition_Ambient_01 music file missing".to_string())?;
    let emerald = db
        .map("emerald_crossing")
        .ok_or_else(|| "emerald_crossing map missing".to_string())?;
    let water_polygon = emerald
        .water_polygons
        .first()
        .map(|polygon| polygon.name.clone())
        .ok_or_else(|| "emerald_crossing water polygon missing".to_string())?;
    let mut terrain_textures = BTreeSet::new();
    for map in db.maps.values() {
        for class in &map.terrain_classes {
            terrain_textures.insert(class.texture.clone());
        }
    }
    let terrain_textures: Vec<String> = terrain_textures.into_iter().collect();
    Ok(json!({
        "ok": true,
        "models": models,
        "audio": { "wav": wav, "mp3": mp3 },
        "map": {
            "id": "emerald_crossing",
            "data_path": "maps/emerald_crossing.data",
            "water_polygon": water_polygon,
            "terrain_textures": terrain_textures,
        },
        "shader": "res://shaders/team_color.gdshader",
    }))
}

#[godot_api]
impl DataCatalog {
    #[func]
    pub fn load_data(&mut self, data_root: GString) -> bool {
        let root = data_root.to_string();
        let root = if root.ends_with("://") {
            root.as_str()
        } else {
            root.trim_end_matches('/')
        };
        let result = load_database_with(|relative| read_data_file(root, relative));
        match result {
            Ok(db) => {
                self.db = Some(db);
                self.last_error.clear();
                true
            }
            Err(err) => {
                self.last_error = err.to_string();
                false
            }
        }
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    #[func]
    pub fn get_summary_json(&self) -> GString {
        let Some(db) = &self.db else {
            return GString::from(error_payload(&self.last_error).as_str());
        };
        let summary = db.summary();
        let Ok(mut value) = serde_json::to_value(summary) else {
            return GString::from(error_payload("failed to serialize summary").as_str());
        };
        if let Some(map) = value.as_object_mut() {
            map.insert("ok".to_string(), Value::Bool(true));
            map.insert("loaded".to_string(), Value::Bool(true));
        }
        GString::from(value.to_string().as_str())
    }

    #[func]
    pub fn get_gate_manifest_json(&self) -> GString {
        let Some(db) = &self.db else {
            return GString::from(error_payload(&self.last_error).as_str());
        };
        match gate_manifest(db) {
            Ok(value) => GString::from(value.to_string().as_str()),
            Err(message) => GString::from(error_payload(&message).as_str()),
        }
    }
}

impl DataCatalog {
    pub(crate) fn database(&self) -> Option<&GameDatabase> {
        self.db.as_ref()
    }
}
