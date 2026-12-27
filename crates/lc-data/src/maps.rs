// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed serde schema for exported per-map `maps/<id>.data` payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{StringKey, TemplateId};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapData {
    pub border: i64,
    pub display_key: StringKey,
    pub height: i64,
    pub height_scale: String,
    pub heights: Vec<u8>,
    pub id: String,
    pub initial_camera: MapCameraDef,
    pub is_campaign: bool,
    pub is_multiplayer: bool,
    pub is_shell_map: bool,
    pub lighting: MapLightingDef,
    pub name: String,
    pub num_players: i64,
    pub objects: Vec<MapObjectDef>,
    pub perimeter_triggers: Vec<PerimeterTriggerDef>,
    pub playable_height: i64,
    pub playable_width: i64,
    pub player_starts: Vec<PlayerStartDef>,
    pub schema_version: u32,
    pub shadow_color: u32,
    pub supply_positions: Vec<MapPositionDef>,
    pub tech_positions: Vec<MapPositionDef>,
    pub terrain_classes: Vec<TerrainClassDef>,
    pub tile_class_index: Vec<u8>,
    pub time_of_day: i64,
    pub water_polygons: Vec<WaterPolygonDef>,
    pub waypoints: Vec<WaypointDef>,
    pub weather: String,
    pub width: i64,
    pub world_name: String,
    pub world_xy_factor: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapCameraDef {
    pub name: String,
    pub x: String,
    pub y: String,
    pub z: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapLightingDef {
    pub times_of_day: Vec<MapLightSetDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapLightSetDef {
    pub object_1: LightSpecDef,
    pub object_2: LightSpecDef,
    pub object_main: LightSpecDef,
    pub terrain_1: LightSpecDef,
    pub terrain_2: LightSpecDef,
    pub terrain_main: LightSpecDef,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LightSpecDef {
    pub ambient: [String; 3],
    pub diffuse: [String; 3],
    pub light_pos: [String; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WaterPolygonDef {
    pub is_river: bool,
    pub layer_name: String,
    pub name: String,
    pub points: Vec<[i64; 3]>,
    pub river_start: i64,
    pub surface_z: String,
    pub trigger_id: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PerimeterTriggerDef {
    pub kind: String,
    pub name: String,
    pub player: i64,
    pub points: Vec<[i64; 3]>,
    pub trigger_id: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapObjectDef {
    pub angle: String,
    pub owner: String,
    pub properties: BTreeMap<String, String>,
    pub template: TemplateId,
    pub x: String,
    pub y: String,
    pub z: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WaypointDef {
    pub bi_directional: bool,
    pub id: i64,
    pub links: Vec<i64>,
    pub name: String,
    pub path_labels: Vec<String>,
    pub x: String,
    pub y: String,
    pub z: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerStartDef {
    pub name: String,
    pub player: i64,
    pub x: String,
    pub y: String,
    pub z: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainClassDef {
    pub first_tile: i64,
    pub name: String,
    pub num_tiles: i64,
    pub texture: String,
    pub width: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapPositionDef {
    pub template: TemplateId,
    pub x: String,
    pub y: String,
    pub z: String,
}
