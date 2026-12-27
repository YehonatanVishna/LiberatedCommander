// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed serde schemas for audio, cursor, mapped-image, and map manifest `.data` files.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{AudioEventId, StringKey};

// ---------------------------------------------------------------------------
// audio_events.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AudioEventsTable {
    pub schema_version: u32,
    pub eva: BTreeMap<String, EvaEventDef>,
    pub misc_audio: BTreeMap<String, AudioEventId>,
    pub music: BTreeMap<String, MusicTrackDef>,
    pub settings: AudioSettingsDef,
    pub sound_effects: BTreeMap<String, SoundEffectDef>,
    pub speech: BTreeMap<String, SpeechEventDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EvaEventDef {
    pub expiration_time_ms: i64,
    pub priority: i64,
    pub side_sounds: BTreeMap<String, Vec<String>>,
    pub time_between_checks_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MusicTrackDef {
    pub file: String,
    pub filename: String,
    pub kind: String,
    pub volume: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSettingsDef {
    pub audio_footprint_bytes: i64,
    pub default_2d_speaker_type: i64,
    pub default_3d_sound_volume: i64,
    pub default_3d_speaker_type: i64,
    pub default_money_transaction_volume: i64,
    pub default_music_volume: i64,
    pub default_sound_volume: i64,
    pub default_speech_volume: i64,
    pub global_max_range: i64,
    pub global_min_range: i64,
    pub microphone_height_above_terrain: f64,
    pub microphone_max_percent_between_ground_and_camera: i64,
    pub min_sample_volume: i64,
    pub output_bits: i64,
    pub output_channels: i64,
    pub output_rate: i64,
    pub relative_2d_volume: i64,
    pub sample_count_2d: i64,
    pub sample_count_3d: i64,
    pub sounds_extension: String,
    pub stream_count: i64,
    pub time_between_drawable_sounds_ms: i64,
    pub time_to_fade_audio_ms: i64,
    pub use_digital: bool,
    pub use_midi: bool,
    pub zoom_max_distance: f64,
    pub zoom_min_distance: f64,
    pub zoom_sound_volume_percent: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoundEffectDef {
    pub files: Vec<String>,
    pub limit: i64,
    #[serde(rename = "loop")]
    pub is_loop: bool,
    pub max_range: i64,
    pub min_range: i64,
    pub min_volume: i64,
    pub priority: String,
    pub sounds: Vec<String>,
    pub types: Vec<String>,
    pub volume: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpeechEventDef {
    pub file: String,
    pub filename: String,
    pub types: Vec<String>,
    pub volume: i64,
}

// ---------------------------------------------------------------------------
// cursors.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CursorsTable {
    pub schema_version: u32,
    pub cursors: Vec<CursorDef>,
    pub default_cursor: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CursorDef {
    pub default_frame: i64,
    pub fps: f64,
    pub frames: Vec<String>,
    pub height: i64,
    pub hotspot_x: i64,
    pub hotspot_y: i64,
    pub jiffies: i64,
    pub name: String,
    pub sequence: Vec<i64>,
    pub step_jiffies: Vec<i64>,
    pub width: i64,
}

// ---------------------------------------------------------------------------
// mapped_images.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MappedImageDef {
    pub bottom: i64,
    pub height: i64,
    pub left: i64,
    pub name: String,
    pub right: i64,
    pub status: String,
    pub texture: String,
    pub texture_height: i64,
    pub texture_source: String,
    pub texture_width: i64,
    pub top: i64,
    pub width: i64,
}

// ---------------------------------------------------------------------------
// maps_manifest.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapsManifest {
    pub schema_version: u32,
    pub maps: Vec<MapManifestEntry>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapManifestEntry {
    pub data_path: String,
    pub data_sha256: String,
    pub display_key: StringKey,
    pub height: i64,
    pub id: String,
    pub is_campaign: bool,
    pub is_multiplayer: bool,
    pub is_shell_map: bool,
    pub minimap_path: String,
    pub minimap_sha256: String,
    pub name: String,
    pub num_players: i64,
    pub playable_height: i64,
    pub playable_width: i64,
    pub preview_path: String,
    pub preview_sha256: String,
    pub width: i64,
}
