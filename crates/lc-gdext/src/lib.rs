// SPDX-License-Identifier: GPL-3.0-or-later
//! Godot 4 GDExtension entry crate bridging `lc-sim` to Godot nodes.

mod camera_rig;
mod context_orders;
mod data_catalog;
mod input_controller;
mod map_view;
mod selection;
mod view_sync;
mod world_input;
pub use camera_rig::{
    CAMERA_DEGREES_PER_TURN, CameraMapData, CameraPose, CameraRig, CameraRigError, CameraSettings,
    CameraState, MAX_CAMERA_COORD_ABS, parse_plain_decimal_f64,
};
pub use context_orders::{
    ContextOrderError, ORDER_COORD_SCALE, build_context_order_command, collect_controllable_slots,
    live_entity_for_slot, live_unit_ids_for_slots, parse_context_order_kind, world_coord_to_raw,
};
pub use data_catalog::DataCatalog;
use godot::classes::{INode3D, Label3D, Node3D};
use godot::obj::WithBaseField;
use godot::prelude::*;
pub use input_controller::{
    ClickDragThresholds, INPUT_DEFAULTS_SCHEMA_VERSION, InputBinding, InputController,
    InputControllerError, InputDefaultsConfig, InputMode, InputModifiers, InputRouteDecision,
    InputSeedAction, InputSeedPlan, PointerButton, PointerGesture, build_input_seed_plan,
    classify_click_or_drag, parse_input_key, parse_input_modifiers, resolve_pointer_route,
};
use lc_sim::{BrainOrder, World};
pub use map_view::{
    MAX_WATER_COORD_ABS, MAX_WATER_POLYGON_POINTS, MAX_WATER_POLYGONS, MAX_WATER_SURFACE_Z_ABS,
    MapView, MapViewError, TERRAIN_CHUNK_CELLS, TERRAIN_NORMAL_Y, TERRAIN_UV_WORLD_UNITS,
    TerrainChunk, TerrainMap, TerrainMeshData, WaterPolygonView,
};
pub use selection::{
    ContextEntity, ContextModifiers, ContextOrderKind, ContextResolution, MAX_SELECTION_SLOTS,
    SelectionController, SelectionError, SelectionState, object_template_by_index,
    resolve_context_order,
};
pub use view_sync::{
    DEBUG_SCENARIO_ENTITY_COUNT, MAX_VIEW_SLOTS, RenderEntitySample, VIEW_ANIM_IDLE,
    VIEW_ANIM_WALK, VIEW_TEAM_COLOR_SHADER_PATH, ViewCatalog, ViewPose, ViewSlotState, ViewSync,
    ViewSyncCore, ViewSyncDelta, ViewSyncError, ViewTemplateDef, build_debug_world,
    clamp_view_alpha, interpolate_angle_rad, interpolate_pose, sage_to_godot,
    sample_world_entities, view_animation_for_speed,
};
pub use world_input::{
    PickCandidate, WORLD_INPUT_DEFAULT_VIEWPORT_HEIGHT, WORLD_PICK_RADIUS_PX,
    WORLD_RAY_BISECT_ITERATIONS, WORLD_RAY_MARCH_STEP, WORLD_RAY_MAX_DISTANCE, WorldInput,
    box_select_candidates, drag_delta_to_pan, pick_best_candidate, raycast_terrain,
    route_decision_from_name,
};
struct LiberatedCommanderExtension;

#[gdextension]
unsafe impl ExtensionLibrary for LiberatedCommanderExtension {}

/// Phase 0 simulation root node (`type="SimRoot"` in `.tscn`).
/// Drives a deterministic `lc_sim::World` at 30 Hz fixed logic ticks on top of a
/// render-frame accumulator (`process` delta), never mutating simulation from UI.
#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct SimRoot {
    world: World,
    accumulator: f64,
    paused: bool,
    initialized_once: bool,
    last_error: String,
    base: Base<Node3D>,
}

const TICK_SECONDS: f64 = 1.0 / 30.0;
const MAX_STEPS_PER_FRAME: i32 = 8;
const DEFAULT_WORLD_SEED: u64 = 0x4C43_2026_0000_0001;
const DEFAULT_STARTING_CREDITS: u32 = 10_000;

#[godot_api]
impl INode3D for SimRoot {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            world: World::new(DEFAULT_WORLD_SEED, 3, DEFAULT_STARTING_CREDITS),
            accumulator: 0.0,
            paused: false,
            initialized_once: false,
            last_error: String::new(),
            base,
        }
    }

    fn ready(&mut self) {
        if !self.initialized_once {
            self.initialized_once = true;
            // One-time warm-up of 30 fixed ticks so initial status shows deterministic non-zero tick/hash.
            // Guarded so request_ready() or scene-tree re-entry cannot inject extra ticks.
            self.world.step_ticks(30);
        }
        self.publish_status();
    }

    fn process(&mut self, delta: f32) {
        if self.paused {
            return;
        }
        // Render delta float stays strictly inside lc-gdext's frame accumulator;
        // lc-sim only ever sees whole fixed 30 Hz tick steps.
        self.accumulator += f64::from(delta);
        let mut steps = 0_i32;
        while self.accumulator >= TICK_SECONDS && steps < MAX_STEPS_PER_FRAME {
            self.world.step_tick();
            self.accumulator -= TICK_SECONDS;
            steps += 1;
        }
        if steps == MAX_STEPS_PER_FRAME && self.accumulator > TICK_SECONDS {
            // Clamp spiral-of-death backlog; presentation slows rather than sim skipping ticks.
            self.accumulator = TICK_SECONDS;
        }
    }
}

#[godot_api]
impl SimRoot {
    #[func]
    pub fn get_tick(&self) -> i64 {
        i64::try_from(self.world.tick()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_state_hash_hex(&self) -> GString {
        GString::from(format!("{:016X}", self.world.hash_state()).as_str())
    }

    #[func]
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    #[func]
    pub fn get_alive_entity_count(&self) -> i64 {
        i64::try_from(self.world.alive_entity_count()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_pending_command_count(&self) -> i64 {
        i64::try_from(self.world.pending_commands()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_applied_command_count(&self) -> i64 {
        i64::try_from(self.world.applied_commands()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_rejected_command_count(&self) -> i64 {
        i64::try_from(self.world.rejected_commands()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_entity_brain_order(&self, slot: i64) -> GString {
        let Some(id) = live_entity_for_slot(&self.world, slot) else {
            return GString::from("");
        };
        let Some(brain) = self.world.entity_brain(id) else {
            return GString::from("");
        };
        GString::from(brain.order().as_str())
    }

    #[func]
    pub fn get_entity_brain_order_target_slot(&self, slot: i64) -> i64 {
        let Some(id) = live_entity_for_slot(&self.world, slot) else {
            return -1;
        };
        let Some(brain) = self.world.entity_brain(id) else {
            return -1;
        };
        match brain.order() {
            BrainOrder::AttackTarget(target) => i64::from(target.slot()),
            _ => -1,
        }
    }

    #[func]
    pub fn get_entity_brain_order_target_x_raw(&self, slot: i64) -> i64 {
        let Some(id) = live_entity_for_slot(&self.world, slot) else {
            return 0;
        };
        let Some(brain) = self.world.entity_brain(id) else {
            return 0;
        };
        match brain.order() {
            BrainOrder::MoveTo(point)
            | BrainOrder::AttackMove(point)
            | BrainOrder::Guard(point) => i64::from(point.x.to_raw()),
            _ => 0,
        }
    }

    #[func]
    pub fn get_entity_brain_order_target_y_raw(&self, slot: i64) -> i64 {
        let Some(id) = live_entity_for_slot(&self.world, slot) else {
            return 0;
        };
        let Some(brain) = self.world.entity_brain(id) else {
            return 0;
        };
        match brain.order() {
            BrainOrder::MoveTo(point)
            | BrainOrder::AttackMove(point)
            | BrainOrder::Guard(point) => i64::from(point.y.to_raw()),
            _ => 0,
        }
    }

    #[func]
    pub fn load_map_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool {
        let map_id = map_id.to_string();
        let map = {
            let catalog_ref = catalog.bind();
            match catalog_ref.database() {
                None => {
                    self.last_error = "data catalog has no loaded database".to_string();
                    return false;
                }
                Some(db) => match db.map(map_id.as_str()) {
                    None => {
                        self.last_error = "map not found".to_string();
                        return false;
                    }
                    Some(found) => found.clone(),
                },
            }
        };

        let players = match u32::try_from(map.num_players) {
            Ok(value) if (1..=lc_sim::MAX_SHROUD_PLAYERS).contains(&value) => value,
            _ => {
                self.last_error = "invalid map player count".to_string();
                return false;
            }
        };

        match World::from_map(DEFAULT_WORLD_SEED, players, DEFAULT_STARTING_CREDITS, &map) {
            Ok(world) => {
                self.world = world;
                self.accumulator = 0.0;
                self.paused = false;
                self.initialized_once = true;
                self.last_error.clear();
                self.publish_status();
                true
            }
            Err(error) => {
                self.last_error = format!("failed to load map world: {error}");
                false
            }
        }
    }

    #[func]
    pub fn issue_context_order(
        &mut self,
        kind: GString,
        unit_slots: PackedInt32Array,
        target_slot: i64,
        target_x: f64,
        target_y: f64,
        local_player: i64,
    ) -> bool {
        let kind_name = kind.to_string();
        let Some(parsed) = parse_context_order_kind(kind_name.as_str()) else {
            self.last_error = ContextOrderError::UnknownKind.to_string();
            return false;
        };

        if parsed == ContextOrderKind::None {
            self.last_error.clear();
            return true;
        }

        let player = match u32::try_from(local_player) {
            Ok(value) => value,
            Err(_) => {
                self.last_error = ContextOrderError::InvalidPlayer.to_string();
                return false;
            }
        };
        if self.world.treasury_credits(player).is_none() {
            self.last_error = ContextOrderError::InvalidPlayer.to_string();
            return false;
        }

        let selected_slots: Vec<u32> = unit_slots
            .as_slice()
            .iter()
            .filter_map(|raw| u32::try_from(*raw).ok())
            .collect();
        let units = live_unit_ids_for_slots(&self.world, &selected_slots, player);

        let target_entity = if matches!(
            parsed,
            ContextOrderKind::Attack | ContextOrderKind::ForceAttack
        ) {
            live_entity_for_slot(&self.world, target_slot)
        } else {
            None
        };

        let command = match build_context_order_command(
            parsed,
            player,
            units,
            target_entity,
            Some((target_x, target_y)),
        ) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };

        match command {
            None => {
                self.last_error.clear();
                true
            }
            Some(command) => {
                if self.world.enqueue_command(command) {
                    self.last_error.clear();
                    true
                } else {
                    self.last_error = ContextOrderError::QueueFull.to_string();
                    false
                }
            }
        }
    }

    pub(crate) fn world(&self) -> &World {
        &self.world
    }

    #[func]
    pub fn get_render_alpha(&self) -> f64 {
        view_sync::clamp_view_alpha(self.accumulator / TICK_SECONDS)
    }

    #[func]
    pub fn load_debug_scenario_from_catalog(
        &mut self,
        catalog: Gd<DataCatalog>,
        map_id: GString,
    ) -> bool {
        let map_id = map_id.to_string();
        let (objects, map, players) = {
            let catalog_ref = catalog.bind();
            let db = match catalog_ref.database() {
                None => {
                    self.last_error = "data catalog has no loaded database".to_string();
                    return false;
                }
                Some(db) => db,
            };
            let map = match db.map(map_id.as_str()) {
                None => {
                    self.last_error = "map not found".to_string();
                    return false;
                }
                Some(found) => found.clone(),
            };
            let players = match u32::try_from(map.num_players) {
                Ok(value) if (1..=lc_sim::MAX_SHROUD_PLAYERS).contains(&value) => value,
                _ => {
                    self.last_error = "invalid map player count".to_string();
                    return false;
                }
            };
            (db.objects.clone(), map, players)
        };

        let base_world =
            match World::from_map(DEFAULT_WORLD_SEED, players, DEFAULT_STARTING_CREDITS, &map) {
                Ok(world) => world,
                Err(error) => {
                    self.last_error = format!("failed to load map world: {error}");
                    return false;
                }
            };

        let debug_world = match view_sync::build_debug_world(&base_world, &objects) {
            Ok(world) => world,
            Err(error) => {
                self.last_error = format!("failed to build debug scenario: {error}");
                return false;
            }
        };

        self.world = debug_world;
        self.accumulator = 0.0;
        self.paused = false;
        self.initialized_once = true;
        self.last_error.clear();
        self.publish_status();
        true
    }

    fn publish_status(&mut self) {
        let tick = self.world.tick();
        let hash = self.world.hash_state();
        let text = format!("LiberatedCommander sim core ready | tick {tick} | hash {hash:016X}");
        if let Some(mut label) = self.base().try_get_node_as::<Label3D>("../StatusLabel") {
            label.set_text(text.as_str());
        }
        godot_print!("{text}");
    }
}
