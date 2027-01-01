// SPDX-License-Identifier: GPL-3.0-or-later

use godot::builtin::{GString, PackedInt32Array, StringName, Vector2, Vector3};
use godot::classes::{
    Camera3D, INode, Input, InputEvent, InputEventMouseButton, InputMap, Node, Time,
};
use godot::global::MouseButton;
use godot::obj::{Singleton, WithBaseField};
use godot::prelude::*;

use crate::SimRoot;
use crate::camera_rig::CameraRig;
use crate::context_orders::collect_controllable_slots;
use crate::data_catalog::DataCatalog;
use crate::input_controller::{InputController, InputRouteDecision, PointerButton};
use crate::map_view::MapView;
use crate::selection::{SelectionController, object_template_by_index};

pub const WORLD_PICK_RADIUS_PX: f64 = 24.0;
pub const WORLD_RAY_MAX_DISTANCE: f64 = 8192.0;
pub const WORLD_RAY_MARCH_STEP: f64 = 4.0;
pub const WORLD_RAY_BISECT_ITERATIONS: u32 = 24;
pub const WORLD_INPUT_DEFAULT_VIEWPORT_HEIGHT: f64 = 720.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PickCandidate {
    pub entity_slot: u32,
    pub screen_x: f64,
    pub screen_y: f64,
    pub owner: u32,
    pub mobile: bool,
}

pub fn route_decision_from_name(name: &str) -> Option<InputRouteDecision> {
    match name {
        "Gui" => Some(InputRouteDecision::Gui),
        "ModalConfirm" => Some(InputRouteDecision::ModalConfirm),
        "ModalCancel" => Some(InputRouteDecision::ModalCancel),
        "SelectWorld" => Some(InputRouteDecision::SelectWorld),
        "ContextOrder" => Some(InputRouteDecision::ContextOrder),
        "Deselect" => Some(InputRouteDecision::Deselect),
        "BoxSelect" => Some(InputRouteDecision::BoxSelect),
        "CameraScroll" => Some(InputRouteDecision::CameraScroll),
        "None" => Some(InputRouteDecision::None),
        _ => None,
    }
}

pub fn pick_best_candidate(
    candidates: &[PickCandidate],
    click_x: f64,
    click_y: f64,
    local_player: u32,
    radius_px: f64,
) -> Option<u32> {
    if !click_x.is_finite() || !click_y.is_finite() || !radius_px.is_finite() || radius_px < 0.0 {
        return None;
    }
    let radius_sq = radius_px * radius_px;
    let mut best: Option<(bool, f64, u32)> = None;
    for candidate in candidates {
        if !candidate.screen_x.is_finite() || !candidate.screen_y.is_finite() {
            continue;
        }
        let dx = candidate.screen_x - click_x;
        let dy = candidate.screen_y - click_y;
        let dist_sq = dx * dx + dy * dy;
        if !dist_sq.is_finite() || dist_sq > radius_sq {
            continue;
        }
        let own = candidate.owner == local_player;
        let better = match best {
            None => true,
            Some((best_own, best_dist, best_slot)) => {
                if own != best_own {
                    own
                } else if dist_sq != best_dist {
                    dist_sq < best_dist
                } else {
                    candidate.entity_slot < best_slot
                }
            }
        };
        if better {
            best = Some((own, dist_sq, candidate.entity_slot));
        }
    }
    best.map(|(_, _, slot)| slot)
}

pub fn box_select_candidates(
    candidates: &[PickCandidate],
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    local_player: u32,
) -> Vec<u32> {
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return Vec::new();
    }
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    let mut slots: Vec<u32> = Vec::new();
    for candidate in candidates {
        if candidate.owner != local_player || !candidate.mobile {
            continue;
        }
        if !candidate.screen_x.is_finite() || !candidate.screen_y.is_finite() {
            continue;
        }
        if candidate.screen_x >= min_x
            && candidate.screen_x <= max_x
            && candidate.screen_y >= min_y
            && candidate.screen_y <= max_y
        {
            slots.push(candidate.entity_slot);
        }
    }
    slots.sort_unstable();
    slots.dedup();
    slots
}

pub fn raycast_terrain<F: Fn(f64, f64) -> f64>(
    origin: [f64; 3],
    direction: [f64; 3],
    max_distance: f64,
    bounds_min: [f64; 2],
    bounds_max: [f64; 2],
    ground_y_at: F,
) -> Option<[f64; 3]> {
    if !origin.iter().all(|value| value.is_finite())
        || !direction.iter().all(|value| value.is_finite())
        || !max_distance.is_finite()
        || max_distance <= 0.0
        || !bounds_min.iter().all(|value| value.is_finite())
        || !bounds_max.iter().all(|value| value.is_finite())
        || bounds_min[0] > bounds_max[0]
        || bounds_min[1] > bounds_max[1]
    {
        return None;
    }
    let dir_sq =
        direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2];
    let dir_len = dir_sq.sqrt();
    if !dir_len.is_finite() || dir_len <= 0.0 {
        return None;
    }
    let nd = [
        direction[0] / dir_len,
        direction[1] / dir_len,
        direction[2] / dir_len,
    ];
    if !nd.iter().all(|value| value.is_finite()) {
        return None;
    }

    let limit = max_distance.min(WORLD_RAY_MAX_DISTANCE);
    let mut t = 0.0_f64;
    let mut previous_inside: Option<f64> = None;
    loop {
        let px = origin[0] + nd[0] * t;
        let py = origin[1] + nd[1] * t;
        let pz = origin[2] + nd[2] * t;
        if !px.is_finite() || !py.is_finite() || !pz.is_finite() {
            return None;
        }
        let inside = px >= bounds_min[0]
            && px <= bounds_max[0]
            && pz >= bounds_min[1]
            && pz <= bounds_max[1];
        if !inside {
            previous_inside = None;
        } else {
            let ground = ground_y_at(px, pz);
            if !ground.is_finite() {
                return None;
            }
            let diff = py - ground;
            if diff <= 0.0 {
                if let Some(previous_t) = previous_inside {
                    let mut low = previous_t;
                    let mut high = t;
                    for _ in 0..WORLD_RAY_BISECT_ITERATIONS {
                        let mid = 0.5 * (low + high);
                        let mx = origin[0] + nd[0] * mid;
                        let my = origin[1] + nd[1] * mid;
                        let mz = origin[2] + nd[2] * mid;
                        if !mx.is_finite() || !my.is_finite() || !mz.is_finite() {
                            return None;
                        }
                        let mid_ground = ground_y_at(mx, mz);
                        if !mid_ground.is_finite() {
                            return None;
                        }
                        if my - mid_ground <= 0.0 {
                            high = mid;
                        } else {
                            low = mid;
                        }
                    }
                    let hit_x = origin[0] + nd[0] * high;
                    let hit_z = origin[2] + nd[2] * high;
                    if !hit_x.is_finite() || !hit_z.is_finite() {
                        return None;
                    }
                    let hit_ground = ground_y_at(hit_x, hit_z);
                    if !hit_ground.is_finite() {
                        return None;
                    }
                    return Some([hit_x, hit_ground, hit_z]);
                }
                return Some([px, ground, pz]);
            }
            previous_inside = Some(t);
        }
        if t >= limit {
            break;
        }
        let next = t + WORLD_RAY_MARCH_STEP;
        t = if next >= limit { limit } else { next };
    }
    None
}

pub fn drag_delta_to_pan(
    dx_px: f64,
    dy_px: f64,
    camera_height: f64,
    fov_deg: f64,
    viewport_height: f64,
    yaw_deg: f64,
) -> Option<(f64, f64)> {
    if !dx_px.is_finite()
        || !dy_px.is_finite()
        || !camera_height.is_finite()
        || !fov_deg.is_finite()
        || !viewport_height.is_finite()
        || !yaw_deg.is_finite()
    {
        return None;
    }
    if camera_height <= 0.0 || viewport_height <= 0.0 || fov_deg <= 0.0 || fov_deg >= 180.0 {
        return None;
    }
    let world_per_px = 2.0 * camera_height * (fov_deg.to_radians() * 0.5).tan() / viewport_height;
    if !world_per_px.is_finite() || world_per_px <= 0.0 {
        return None;
    }
    let yaw_rad = yaw_deg.to_radians();
    let forward = (yaw_rad.sin(), yaw_rad.cos());
    let right = (yaw_rad.cos(), -yaw_rad.sin());
    let dx_world = (dx_px * right.0 + (-dy_px) * forward.0) * world_per_px;
    let dy_world = (dx_px * right.1 + (-dy_px) * forward.1) * world_per_px;
    if !dx_world.is_finite() || !dy_world.is_finite() {
        return None;
    }
    Some((dx_world, dy_world))
}

#[derive(Copy, Clone)]
struct PointerPress {
    button: PointerButton,
    x: f64,
    y: f64,
    at_ms: u64,
}

#[derive(GodotClass)]
#[class(base=Node)]
pub struct WorldInput {
    catalog: Option<Gd<DataCatalog>>,
    local_player: u32,
    press: Option<PointerPress>,
    last_route: String,
    last_pick_slot: Option<u32>,
    last_target: Option<(f64, f64)>,
    last_error: String,
    base: Base<Node>,
}

#[godot_api]
impl INode for WorldInput {
    fn init(base: Base<Node>) -> Self {
        Self {
            catalog: None,
            local_player: 0,
            press: None,
            last_route: String::new(),
            last_pick_slot: None,
            last_target: None,
            last_error: String::new(),
            base,
        }
    }

    fn ready(&mut self) {
        self.base_mut().set_process_unhandled_input(true);
    }

    fn unhandled_input(&mut self, event: Gd<InputEvent>) {
        let _ = self.handle_input_event(event);
    }
}

impl WorldInput {
    fn reset_pointer_outputs(&mut self) {
        self.last_route.clear();
        self.last_pick_slot = None;
        self.last_target = None;
    }

    fn catalog_handle(&self) -> Result<Gd<DataCatalog>, String> {
        let Some(catalog) = self.catalog.as_ref() else {
            return Err("data catalog is not configured".to_string());
        };
        if !catalog.is_instance_valid() {
            return Err("data catalog is not configured".to_string());
        }
        let has_database = {
            let catalog_ref = catalog.bind();
            catalog_ref.database().is_some()
        };
        if !has_database {
            return Err("data catalog has no loaded database".to_string());
        }
        Ok(catalog.clone())
    }

    fn collect_projected_candidates(&self) -> Result<Vec<PickCandidate>, String> {
        let catalog = self.catalog_handle()?;
        let Some(sim) = self.base().try_get_node_as::<SimRoot>("../SimRoot") else {
            return Err("missing SimRoot sibling".to_string());
        };

        let mut raw_entities: Vec<(u32, u32, u16, f64, f64, f64)> = Vec::new();
        {
            let sim_ref = sim.bind();
            let world = sim_ref.world();
            for id in world.live_entities() {
                let Some(transform) = world.entity_transform(id) else {
                    continue;
                };
                let Some(owner) = world.entity_owner(id) else {
                    continue;
                };
                let Some(template_index) = world.entity_template_index(id) else {
                    continue;
                };
                let position = transform.position();
                let world_x = f64::from(position.x.to_raw()) / 65536.0;
                let world_y = f64::from(position.y.to_raw()) / 65536.0;
                let altitude = f64::from(transform.altitude().to_raw()) / 65536.0;
                raw_entities.push((id.slot(), owner, template_index, world_x, world_y, altitude));
            }
        }

        let mut filtered: Vec<(u32, u32, bool, f64, f64, f64)> = Vec::new();
        {
            let catalog_ref = catalog.bind();
            let Some(db) = catalog_ref.database() else {
                return Err("data catalog has no loaded database".to_string());
            };
            for &(slot, owner, template_index, world_x, world_y, altitude) in &raw_entities {
                let Some(template) = object_template_by_index(&db.objects, template_index) else {
                    continue;
                };
                if !template.kind_of.iter().any(|kind| kind == "SELECTABLE") {
                    continue;
                }
                let mobile = template.locomotor.is_some();
                filtered.push((slot, owner, mobile, world_x, world_y, altitude));
            }
        }

        let Some(camera) = self
            .base()
            .try_get_node_as::<Camera3D>("../CameraRig/Camera3D")
        else {
            return Err("missing Camera3D node".to_string());
        };
        let Some(map_view) = self.base().try_get_node_as::<MapView>("../MapView") else {
            return Err("missing MapView sibling".to_string());
        };

        let mut candidates = Vec::with_capacity(filtered.len());
        for (slot, owner, mobile, world_x, world_y, altitude) in filtered {
            let ground = map_view.bind().height_at_world(world_x, world_y);
            let point = Vector3::new(
                world_x as f32,
                (ground + altitude) as f32,
                (-world_y) as f32,
            );
            if camera.is_position_behind(point) {
                continue;
            }
            let screen = camera.unproject_position(point);
            candidates.push(PickCandidate {
                entity_slot: slot,
                screen_x: f64::from(screen.x),
                screen_y: f64::from(screen.y),
                owner,
                mobile,
            });
        }
        Ok(candidates)
    }

    fn terrain_target_at(
        &self,
        screen_x: f64,
        screen_y: f64,
    ) -> Result<Option<(f64, f64)>, String> {
        let Some(camera) = self
            .base()
            .try_get_node_as::<Camera3D>("../CameraRig/Camera3D")
        else {
            return Err("missing Camera3D node".to_string());
        };
        let Some(map_view) = self.base().try_get_node_as::<MapView>("../MapView") else {
            return Err("missing MapView sibling".to_string());
        };
        let (has_map, bounds_width, bounds_height) = {
            let map_ref = map_view.bind();
            (
                map_ref.has_map(),
                map_ref.get_bounds_width_world(),
                map_ref.get_bounds_height_world(),
            )
        };
        if !has_map {
            return Ok(None);
        }
        let screen_point = Vector2::new(screen_x as f32, screen_y as f32);
        let origin_v = camera.project_ray_origin(screen_point);
        let direction_v = camera.project_ray_normal(screen_point);
        let origin = [
            f64::from(origin_v.x),
            f64::from(origin_v.y),
            f64::from(origin_v.z),
        ];
        let direction = [
            f64::from(direction_v.x),
            f64::from(direction_v.y),
            f64::from(direction_v.z),
        ];
        let hit = raycast_terrain(
            origin,
            direction,
            WORLD_RAY_MAX_DISTANCE,
            [0.0, -bounds_height],
            [bounds_width, 0.0],
            |gx, gz| map_view.bind().height_at_world(gx, -gz),
        );
        Ok(hit.map(|point| (point[0], -point[2])))
    }

    fn dispatch_route(
        &mut self,
        decision: InputRouteDecision,
        press: &PointerPress,
        release_x: f64,
        release_y: f64,
        shift: bool,
    ) -> bool {
        match decision {
            InputRouteDecision::Gui
            | InputRouteDecision::ModalConfirm
            | InputRouteDecision::None => true,
            InputRouteDecision::ModalCancel => {
                let Some(mut ic) = self
                    .base()
                    .try_get_node_as::<InputController>("../InputController")
                else {
                    self.last_error = "missing InputController sibling".to_string();
                    return false;
                };
                let _ = ic.bind_mut().cancel_modal_mode();
                true
            }
            InputRouteDecision::Deselect => {
                let Some(mut sel) = self
                    .base()
                    .try_get_node_as::<SelectionController>("../SelectionController")
                else {
                    self.last_error = "missing SelectionController sibling".to_string();
                    return false;
                };
                sel.bind_mut().clear_selection();
                true
            }
            InputRouteDecision::SelectWorld => {
                self.dispatch_select_world(release_x, release_y, shift)
            }
            InputRouteDecision::BoxSelect => {
                self.dispatch_box_select(press, release_x, release_y, shift)
            }
            InputRouteDecision::ContextOrder => self.dispatch_context_order(release_x, release_y),
            InputRouteDecision::CameraScroll => {
                self.dispatch_camera_scroll(press, release_x, release_y)
            }
        }
    }

    fn dispatch_select_world(&mut self, release_x: f64, release_y: f64, shift: bool) -> bool {
        let candidates = match self.collect_projected_candidates() {
            Ok(value) => value,
            Err(message) => {
                self.last_error = message;
                return false;
            }
        };
        let picked = pick_best_candidate(
            &candidates,
            release_x,
            release_y,
            self.local_player,
            WORLD_PICK_RADIUS_PX,
        );
        self.last_pick_slot = picked;
        let Some(mut sel) = self
            .base()
            .try_get_node_as::<SelectionController>("../SelectionController")
        else {
            self.last_error = "missing SelectionController sibling".to_string();
            return false;
        };
        let ok = match picked {
            Some(slot) => {
                if shift {
                    sel.bind_mut().toggle_slot(i64::from(slot))
                } else {
                    let packed: PackedInt32Array =
                        std::iter::once(i32::try_from(slot).unwrap_or(0)).collect();
                    sel.bind_mut().replace_selection(packed)
                }
            }
            None => {
                if !shift {
                    sel.bind_mut().clear_selection();
                }
                true
            }
        };
        if !ok {
            let error = sel.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }
        self.last_error.clear();
        true
    }

    fn dispatch_box_select(
        &mut self,
        press: &PointerPress,
        release_x: f64,
        release_y: f64,
        shift: bool,
    ) -> bool {
        let candidates = match self.collect_projected_candidates() {
            Ok(value) => value,
            Err(message) => {
                self.last_error = message;
                return false;
            }
        };
        let slots = box_select_candidates(
            &candidates,
            press.x,
            press.y,
            release_x,
            release_y,
            self.local_player,
        );
        let packed: PackedInt32Array = slots
            .into_iter()
            .map(|slot| i32::try_from(slot).unwrap_or(0))
            .collect();
        let Some(mut sel) = self
            .base()
            .try_get_node_as::<SelectionController>("../SelectionController")
        else {
            self.last_error = "missing SelectionController sibling".to_string();
            return false;
        };
        let ok = if shift {
            sel.bind_mut().add_to_selection(packed)
        } else {
            sel.bind_mut().replace_selection(packed)
        };
        if !ok {
            let error = sel.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }
        self.last_error.clear();
        true
    }

    fn dispatch_context_order(&mut self, release_x: f64, release_y: f64) -> bool {
        let candidates = match self.collect_projected_candidates() {
            Ok(value) => value,
            Err(message) => {
                self.last_error = message;
                return false;
            }
        };
        let picked = pick_best_candidate(
            &candidates,
            release_x,
            release_y,
            self.local_player,
            WORLD_PICK_RADIUS_PX,
        );
        let terrain_target = match self.terrain_target_at(release_x, release_y) {
            Ok(value) => value,
            Err(message) => {
                self.last_error = message;
                return false;
            }
        };
        self.last_pick_slot = picked;
        self.last_target = terrain_target;
        let hovered_slot = picked.map(i64::from).unwrap_or(-1);
        let has_terrain_target = terrain_target.is_some();
        let force_action = StringName::from("force_attack");
        let force_attack = InputMap::singleton().has_action(&force_action)
            && Input::singleton().is_action_pressed(&force_action);
        let catalog = match self.catalog_handle() {
            Ok(value) => value,
            Err(message) => {
                self.last_error = message;
                return false;
            }
        };
        let Some(mut sim) = self.base().try_get_node_as::<SimRoot>("../SimRoot") else {
            self.last_error = "missing SimRoot sibling".to_string();
            return false;
        };
        let Some(mut sel) = self
            .base()
            .try_get_node_as::<SelectionController>("../SelectionController")
        else {
            self.last_error = "missing SelectionController sibling".to_string();
            return false;
        };
        let resolved = sel.bind_mut().resolve_context(
            sim.clone(),
            catalog.clone(),
            hovered_slot,
            has_terrain_target,
            i64::from(self.local_player),
            force_attack,
        );
        let resolved_text = resolved.to_string();
        if resolved_text.is_empty() {
            let error = sel.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }

        let (selected_slots_raw, target_slot) = {
            let sel_ref = sel.bind();
            (
                sel_ref.get_selected_slots(),
                sel_ref.get_context_target_slot(),
            )
        };
        let selected_slots: Vec<u32> = selected_slots_raw
            .as_slice()
            .iter()
            .filter_map(|raw| u32::try_from(*raw).ok())
            .collect();

        let controllable_slots = {
            let catalog_ref = catalog.bind();
            let Some(db) = catalog_ref.database() else {
                self.last_error = "data catalog has no loaded database".to_string();
                return false;
            };
            let sim_ref = sim.bind();
            collect_controllable_slots(
                &db.objects,
                sim_ref.world(),
                &selected_slots,
                self.local_player,
            )
        };

        let controllable_packed: PackedInt32Array = controllable_slots
            .iter()
            .filter_map(|slot| i32::try_from(*slot).ok())
            .collect();

        let target_x = terrain_target.map(|target| target.0).unwrap_or(0.0);
        let target_y = terrain_target.map(|target| target.1).unwrap_or(0.0);

        let ok = sim.bind_mut().issue_context_order(
            GString::from(resolved_text.as_str()),
            controllable_packed,
            target_slot,
            target_x,
            target_y,
            i64::from(self.local_player),
        );
        if !ok {
            let error = sim.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }
        self.last_error.clear();
        true
    }

    fn dispatch_camera_scroll(
        &mut self,
        press: &PointerPress,
        release_x: f64,
        release_y: f64,
    ) -> bool {
        let Some(mut rig) = self.base().try_get_node_as::<CameraRig>("../CameraRig") else {
            self.last_error = "missing CameraRig sibling".to_string();
            return false;
        };
        let (height, fov_deg, yaw_deg) = {
            let rig_ref = rig.bind();
            (
                rig_ref.get_height(),
                rig_ref.get_fov_deg(),
                rig_ref.get_yaw_deg(),
            )
        };
        let viewport_height = self
            .base()
            .get_viewport()
            .map(|viewport| f64::from(viewport.get_visible_rect().size.y))
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(WORLD_INPUT_DEFAULT_VIEWPORT_HEIGHT);
        let Some((dx_world, dy_world)) = drag_delta_to_pan(
            release_x - press.x,
            release_y - press.y,
            height,
            fov_deg,
            viewport_height,
            yaw_deg,
        ) else {
            self.last_error = "invalid camera drag parameters".to_string();
            return false;
        };
        let ok = rig.bind_mut().pan(dx_world, dy_world);
        if !ok {
            let error = rig.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }
        self.last_error.clear();
        true
    }
}

#[godot_api]
impl WorldInput {
    #[func]
    pub fn configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool {
        if !catalog.is_instance_valid() {
            self.last_error = "data catalog has no loaded database".to_string();
            return false;
        }
        let has_database = {
            let catalog_ref = catalog.bind();
            catalog_ref.database().is_some()
        };
        if !has_database {
            self.last_error = "data catalog has no loaded database".to_string();
            return false;
        }
        self.catalog = Some(catalog);
        self.last_error.clear();
        true
    }

    #[func]
    pub fn is_configured(&self) -> bool {
        self.catalog
            .as_ref()
            .is_some_and(|catalog| catalog.is_instance_valid())
    }

    #[func]
    pub fn handle_input_event(&mut self, event: Gd<InputEvent>) -> bool {
        let Ok(mouse) = event.clone().try_cast::<InputEventMouseButton>() else {
            return false;
        };
        let button = mouse.get_button_index();
        let pressed = mouse.is_pressed();
        if button == MouseButton::WHEEL_UP || button == MouseButton::WHEEL_DOWN {
            if !pressed {
                return false;
            }
            let notches = if button == MouseButton::WHEEL_UP {
                1
            } else {
                -1
            };
            let Some(mut rig) = self.base().try_get_node_as::<CameraRig>("../CameraRig") else {
                self.last_error = "missing CameraRig sibling".to_string();
                return false;
            };
            let ok = rig.bind_mut().zoom_by_notches(notches);
            if !ok {
                let error = rig.bind().get_last_error();
                self.last_error = error.to_string();
                return false;
            }
            self.last_error.clear();
            return true;
        }

        let pointer_button = if button == MouseButton::LEFT {
            PointerButton::Left
        } else if button == MouseButton::RIGHT {
            PointerButton::Right
        } else {
            return false;
        };

        if pressed {
            if self.press.is_some() {
                self.last_error = "pointer press already active".to_string();
                return false;
            }
            let position = mouse.get_position();
            let x = f64::from(position.x);
            let y = f64::from(position.y);
            if !x.is_finite() || !y.is_finite() {
                self.last_error = "non-finite pointer position".to_string();
                return false;
            }
            self.press = Some(PointerPress {
                button: pointer_button,
                x,
                y,
                at_ms: Time::singleton().get_ticks_msec(),
            });
            self.last_error.clear();
            return true;
        }

        let Some(press) = self.press.take() else {
            self.last_error = "no active pointer press".to_string();
            return false;
        };
        if press.button != pointer_button {
            self.press = Some(press);
            self.last_error = "pointer release button mismatch".to_string();
            return false;
        }
        let position = mouse.get_position();
        let release_x = f64::from(position.x);
        let release_y = f64::from(position.y);
        if !release_x.is_finite() || !release_y.is_finite() {
            self.last_error = "non-finite pointer position".to_string();
            return false;
        }
        let dx = (release_x - press.x).round() as i64;
        let dy = (release_y - press.y).round() as i64;
        let elapsed_ms = i64::try_from(
            Time::singleton()
                .get_ticks_msec()
                .saturating_sub(press.at_ms),
        )
        .unwrap_or(i64::MAX);

        let gui_hovered = self
            .base()
            .get_viewport()
            .is_some_and(|viewport| viewport.gui_get_hovered_control().is_some());

        let Some(mut ic) = self
            .base()
            .try_get_node_as::<InputController>("../InputController")
        else {
            self.reset_pointer_outputs();
            self.last_error = "missing InputController sibling".to_string();
            return false;
        };
        let gesture = ic.bind_mut().classify_pointer(dx, dy, elapsed_ms);
        if gesture.to_string().is_empty() {
            self.reset_pointer_outputs();
            let error = ic.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }
        let route = ic.bind_mut().route_pointer_action(
            gui_hovered,
            GString::from(press.button.name()),
            gesture,
        );
        let route_text = route.to_string();
        if route_text.is_empty() {
            self.reset_pointer_outputs();
            let error = ic.bind().get_last_error();
            self.last_error = error.to_string();
            return false;
        }
        let Some(decision) = route_decision_from_name(route_text.as_str()) else {
            self.reset_pointer_outputs();
            self.last_error = "unsupported route decision".to_string();
            return false;
        };
        self.last_route = decision.name().to_string();
        self.last_pick_slot = None;
        self.last_target = None;
        self.last_error.clear();
        let shift = mouse.is_shift_pressed();
        self.dispatch_route(decision, &press, release_x, release_y, shift)
    }

    #[func]
    pub fn is_pointer_pressed(&self) -> bool {
        self.press.is_some()
    }

    #[func]
    pub fn get_press_button(&self) -> GString {
        match self.press {
            Some(press) => GString::from(press.button.name()),
            None => GString::from(""),
        }
    }

    #[func]
    pub fn set_local_player(&mut self, local_player: i64) -> bool {
        if local_player < 0 {
            self.last_error = "invalid local player".to_string();
            return false;
        }
        let Ok(value) = u32::try_from(local_player) else {
            self.last_error = "invalid local player".to_string();
            return false;
        };
        self.local_player = value;
        self.last_error.clear();
        true
    }

    #[func]
    pub fn get_local_player(&self) -> i64 {
        i64::from(self.local_player)
    }

    #[func]
    pub fn get_last_route(&self) -> GString {
        GString::from(self.last_route.as_str())
    }

    #[func]
    pub fn get_last_pick_slot(&self) -> i64 {
        match self.last_pick_slot {
            Some(slot) => i64::from(slot),
            None => -1,
        }
    }

    #[func]
    pub fn has_last_target(&self) -> bool {
        self.last_target.is_some()
    }

    #[func]
    pub fn get_last_target_x(&self) -> f64 {
        self.last_target.map(|target| target.0).unwrap_or(0.0)
    }

    #[func]
    pub fn get_last_target_y(&self) -> f64 {
        self.last_target.map(|target| target.1).unwrap_or(0.0)
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(
        entity_slot: u32,
        screen_x: f64,
        screen_y: f64,
        owner: u32,
        mobile: bool,
    ) -> PickCandidate {
        PickCandidate {
            entity_slot,
            screen_x,
            screen_y,
            owner,
            mobile,
        }
    }

    fn assert_near(actual: f64, expected: f64, tolerance: f64, label: &str) -> Result<(), String> {
        if !actual.is_finite() || (actual - expected).abs() > tolerance {
            return Err(format!(
                "{label}: expected {expected}, got {actual} (tolerance {tolerance})"
            ));
        }
        Ok(())
    }

    fn assert_point_near(
        actual: [f64; 3],
        expected: [f64; 3],
        tolerance: f64,
        label: &str,
    ) -> Result<(), String> {
        for (axis, (a, e)) in actual.iter().zip(expected.iter()).enumerate() {
            assert_near(*a, *e, tolerance, &format!("{label}[{axis}]"))?;
        }
        Ok(())
    }

    #[test]
    fn pick_prefers_own_over_closer_enemy_and_respects_radius() -> Result<(), String> {
        let own_far = candidate(5, 30.0, 0.0, 0, true);
        let enemy_near = candidate(1, 5.0, 0.0, 1, true);
        assert_eq!(
            pick_best_candidate(&[own_far, enemy_near], 0.0, 0.0, 0, 40.0),
            Some(5)
        );

        let own_outside = candidate(6, 100.0, 0.0, 0, true);
        assert_eq!(
            pick_best_candidate(&[own_outside, enemy_near], 0.0, 0.0, 0, 40.0),
            Some(1)
        );

        let boundary = candidate(2, 0.0, 40.0, 1, false);
        assert_eq!(pick_best_candidate(&[boundary], 0.0, 0.0, 0, 40.0), Some(2));
        let beyond = candidate(3, 0.0, 40.0001, 1, false);
        assert_eq!(pick_best_candidate(&[beyond], 0.0, 0.0, 0, 40.0), None);

        let exact_hit = candidate(4, 0.0, 0.0, 1, false);
        assert_eq!(pick_best_candidate(&[exact_hit], 0.0, 0.0, 0, 0.0), Some(4));
        let offset_hit = candidate(4, 0.5, 0.0, 1, false);
        assert_eq!(pick_best_candidate(&[offset_hit], 0.0, 0.0, 0, 0.0), None);
        Ok(())
    }

    #[test]
    fn pick_distance_tiebreak_slot_and_invalid_inputs() -> Result<(), String> {
        let closer = candidate(7, 3.0, 4.0, 1, true);
        let farther = candidate(8, 6.0, 8.0, 1, true);
        assert_eq!(
            pick_best_candidate(&[farther, closer], 0.0, 0.0, 0, 20.0),
            Some(7)
        );

        let tie_high = candidate(9, -3.0, 4.0, 1, true);
        let tie_low = candidate(4, 3.0, 4.0, 1, true);
        assert_eq!(
            pick_best_candidate(&[tie_high, tie_low], 0.0, 0.0, 0, 20.0),
            Some(4)
        );
        assert_eq!(
            pick_best_candidate(&[tie_low, tie_high], 0.0, 0.0, 0, 20.0),
            Some(4)
        );

        let non_finite_candidate = candidate(10, f64::NAN, 0.0, 1, true);
        let finite_candidate = candidate(11, 3.0, 4.0, 1, true);
        assert_eq!(
            pick_best_candidate(&[non_finite_candidate, finite_candidate], 0.0, 0.0, 0, 20.0),
            Some(11)
        );

        assert_eq!(
            pick_best_candidate(&[finite_candidate], f64::NAN, 0.0, 0, 20.0),
            None
        );
        assert_eq!(
            pick_best_candidate(&[finite_candidate], 0.0, f64::INFINITY, 0, 20.0),
            None
        );
        assert_eq!(
            pick_best_candidate(&[finite_candidate], 0.0, 0.0, 0, -1.0),
            None
        );
        assert_eq!(
            pick_best_candidate(&[finite_candidate], 0.0, 0.0, 0, f64::NAN),
            None
        );
        assert_eq!(
            pick_best_candidate(&[finite_candidate], 0.0, 0.0, 0, f64::INFINITY),
            None
        );
        assert_eq!(pick_best_candidate(&[], 0.0, 0.0, 0, 20.0), None);
        Ok(())
    }

    #[test]
    fn box_select_normalizes_rect_filters_owned_mobile_and_dedupes() -> Result<(), String> {
        let candidates = [
            candidate(3, 10.0, 10.0, 0, true),
            candidate(1, 20.0, 20.0, 0, true),
            candidate(2, 15.0, 15.0, 1, true),
            candidate(4, 15.0, 15.0, 0, false),
            candidate(5, 50.0, 50.0, 0, true),
            candidate(3, 10.0, 10.0, 0, true),
        ];
        assert_eq!(
            box_select_candidates(&candidates, 20.0, 20.0, 10.0, 10.0, 0),
            vec![1, 3]
        );
        assert_eq!(
            box_select_candidates(&candidates, 10.0, 10.0, 20.0, 20.0, 0),
            vec![1, 3]
        );
        assert_eq!(
            box_select_candidates(&candidates, 10.0, 10.0, 20.0, 20.0, 1),
            vec![2]
        );
        assert!(box_select_candidates(&candidates, 30.0, 30.0, 40.0, 40.0, 0).is_empty());
        Ok(())
    }

    #[test]
    fn box_select_rejects_nonfinite_and_empty() -> Result<(), String> {
        let candidates = [
            candidate(6, f64::NAN, 15.0, 0, true),
            candidate(7, 15.0, f64::INFINITY, 0, true),
            candidate(8, 15.0, 15.0, 0, true),
            candidate(9, 15.0, 16.0, 0, true),
        ];
        for (x0, y0, x1, y1) in [
            (f64::NAN, 0.0, 20.0, 20.0),
            (0.0, f64::NAN, 20.0, 20.0),
            (0.0, 0.0, f64::INFINITY, 20.0),
            (0.0, 0.0, 20.0, f64::NEG_INFINITY),
        ] {
            assert!(box_select_candidates(&candidates, x0, y0, x1, y1, 0).is_empty());
        }
        assert_eq!(
            box_select_candidates(&candidates, 0.0, 0.0, 20.0, 20.0, 0),
            vec![8, 9]
        );
        assert_eq!(
            box_select_candidates(&candidates, 15.0, 15.0, 15.0, 15.0, 0),
            vec![8]
        );
        assert!(box_select_candidates(&[], 0.0, 0.0, 20.0, 20.0, 0).is_empty());
        Ok(())
    }

    #[test]
    fn drag_delta_to_pan_scale_yaw_and_directions() -> Result<(), String> {
        let cases = [
            (0.0, 10.0, 20.0),
            (90.0, 20.0, -10.0),
            (180.0, -10.0, -20.0),
            (270.0, -20.0, 10.0),
        ];
        for (yaw, expected_x, expected_y) in cases {
            let (dx, dy) = drag_delta_to_pan(10.0, -20.0, 100.0, 90.0, 200.0, yaw)
                .ok_or_else(|| format!("missing pan at yaw {yaw}"))?;
            assert_near(dx, expected_x, 1e-9, "pan dx")?;
            assert_near(dy, expected_y, 1e-9, "pan dy")?;
        }
        for yaw in [0.0, 45.0, 90.0, 180.0, 270.0] {
            let (dx, dy) = drag_delta_to_pan(0.0, 0.0, 100.0, 90.0, 200.0, yaw)
                .ok_or_else(|| format!("missing zero pan at yaw {yaw}"))?;
            assert_near(dx, 0.0, 1e-12, "zero pan dx")?;
            assert_near(dy, 0.0, 1e-12, "zero pan dy")?;
        }
        let (dx, dy) = drag_delta_to_pan(-5.0, 7.0, 100.0, 90.0, 200.0, 0.0)
            .ok_or_else(|| "missing pan mixed".to_string())?;
        assert_near(dx, -5.0, 1e-9, "mixed dx")?;
        assert_near(dy, -7.0, 1e-9, "mixed dy")?;

        let scale = 30.0_f64.to_radians().tan();
        let (sx, sy) = drag_delta_to_pan(10.0, -20.0, 100.0, 60.0, 200.0, 0.0)
            .ok_or_else(|| "missing pan scaled".to_string())?;
        assert_near(sx, 10.0 * scale, 1e-9, "scaled dx")?;
        assert_near(sy, 20.0 * scale, 1e-9, "scaled dy")?;
        Ok(())
    }

    #[test]
    fn drag_delta_to_pan_rejects_nonfinite_and_out_of_range() -> Result<(), String> {
        let valid = drag_delta_to_pan(1.0, 2.0, 100.0, 50.0, 720.0, 30.0);
        assert!(valid.is_some());

        assert!(drag_delta_to_pan(f64::NAN, 0.0, 100.0, 50.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, f64::INFINITY, 100.0, 50.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, f64::NAN, 50.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, f64::INFINITY, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 50.0, f64::NAN, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 50.0, 720.0, f64::NEG_INFINITY).is_none());

        assert!(drag_delta_to_pan(0.0, 0.0, 0.0, 50.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, -1.0, 50.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 50.0, 0.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 50.0, -5.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 0.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, -10.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 180.0, 720.0, 0.0).is_none());
        assert!(drag_delta_to_pan(0.0, 0.0, 100.0, 181.0, 720.0, 0.0).is_none());
        Ok(())
    }

    #[test]
    fn raycast_terrain_flat_plane_and_max_distance() -> Result<(), String> {
        let ground = |_x: f64, _z: f64| 0.0_f64;
        let bounds_min = [-100.0, -100.0];
        let bounds_max = [100.0, 100.0];

        let hit = raycast_terrain(
            [0.0, 10.0, 0.0],
            [0.0, -1.0, 0.0],
            100.0,
            bounds_min,
            bounds_max,
            ground,
        )
        .ok_or_else(|| "missing vertical hit".to_string())?;
        assert_point_near(hit, [0.0, 0.0, 0.0], 1e-4, "vertical")?;

        let hit = raycast_terrain(
            [-10.0, 10.0, 0.0],
            [1.0, -1.0, 0.0],
            100.0,
            bounds_min,
            bounds_max,
            ground,
        )
        .ok_or_else(|| "missing diagonal hit".to_string())?;
        assert_point_near(hit, [0.0, 0.0, 0.0], 1e-3, "diagonal")?;

        assert!(
            raycast_terrain(
                [-10.0, 10.0, 0.0],
                [1.0, -1.0, 0.0],
                10.0,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );

        let hit = raycast_terrain(
            [0.0, 8.0, 0.0],
            [0.0, -1.0, 0.0],
            8.0,
            bounds_min,
            bounds_max,
            ground,
        )
        .ok_or_else(|| "missing exact distance hit".to_string())?;
        assert_point_near(hit, [0.0, 0.0, 0.0], 1e-4, "exact distance")?;

        assert!(
            raycast_terrain(
                [0.0, 10.0, 0.0],
                [0.0, 1.0, 0.0],
                100.0,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );
        Ok(())
    }

    #[test]
    fn raycast_terrain_sloped_surface_and_bounds() -> Result<(), String> {
        let sloped = |gx: f64, _gz: f64| 0.25 * gx;
        let hit = raycast_terrain(
            [10.0, 10.0, 0.0],
            [0.0, -1.0, 0.0],
            100.0,
            [-100.0, -100.0],
            [100.0, 100.0],
            sloped,
        )
        .ok_or_else(|| "missing sloped hit".to_string())?;
        assert_point_near(hit, [10.0, 2.5, 0.0], 1e-4, "sloped")?;

        assert!(
            raycast_terrain(
                [200.0, 10.0, 0.0],
                [0.0, -1.0, 0.0],
                100.0,
                [-100.0, -100.0],
                [100.0, 100.0],
                |_x, _z| 0.0,
            )
            .is_none()
        );

        let hit = raycast_terrain(
            [100.0, 10.0, 0.0],
            [0.0, -1.0, 0.0],
            100.0,
            [-100.0, -100.0],
            [100.0, 100.0],
            |_x, _z| 0.0,
        )
        .ok_or_else(|| "missing bounds edge hit".to_string())?;
        assert_point_near(hit, [100.0, 0.0, 0.0], 1e-4, "bounds edge")?;
        Ok(())
    }

    #[test]
    fn raycast_terrain_rejects_invalid_and_nonfinite_ground() -> Result<(), String> {
        let ground = |_x: f64, _z: f64| 0.0_f64;
        let bounds_min = [-100.0, -100.0];
        let bounds_max = [100.0, 100.0];
        let valid_origin = [0.0, 10.0, 0.0];
        let valid_dir = [0.0, -1.0, 0.0];

        assert!(
            raycast_terrain(
                valid_origin,
                [0.0, 0.0, 0.0],
                100.0,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                [f64::NAN, -1.0, 0.0],
                100.0,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                [f64::NAN, 10.0, 0.0],
                valid_dir,
                100.0,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                f64::INFINITY,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                100.0,
                [f64::NAN, -100.0],
                bounds_max,
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                100.0,
                bounds_min,
                [100.0, f64::INFINITY],
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                100.0,
                [100.0, -100.0],
                [-100.0, 100.0],
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                100.0,
                [-100.0, 100.0],
                [100.0, -100.0],
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(valid_origin, valid_dir, 0.0, bounds_min, bounds_max, ground,)
                .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                -5.0,
                bounds_min,
                bounds_max,
                ground,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                100.0,
                bounds_min,
                bounds_max,
                |_x, _z| f64::NAN,
            )
            .is_none()
        );
        assert!(
            raycast_terrain(
                valid_origin,
                valid_dir,
                100.0,
                bounds_min,
                bounds_max,
                |_x, _z| f64::INFINITY,
            )
            .is_none()
        );

        let hit = raycast_terrain(
            [3.0, -2.0, 4.0],
            [0.0, 1.0, 0.0],
            100.0,
            bounds_min,
            bounds_max,
            |_x, _z| 7.0,
        )
        .ok_or_else(|| "missing below-ground first sample hit".to_string())?;
        assert_point_near(hit, [3.0, 7.0, 4.0], 1e-9, "below ground")?;
        Ok(())
    }

    #[test]
    fn route_decision_from_name_exhaustive_and_unknown() -> Result<(), String> {
        let expected = [
            ("Gui", InputRouteDecision::Gui),
            ("ModalConfirm", InputRouteDecision::ModalConfirm),
            ("ModalCancel", InputRouteDecision::ModalCancel),
            ("SelectWorld", InputRouteDecision::SelectWorld),
            ("ContextOrder", InputRouteDecision::ContextOrder),
            ("Deselect", InputRouteDecision::Deselect),
            ("BoxSelect", InputRouteDecision::BoxSelect),
            ("CameraScroll", InputRouteDecision::CameraScroll),
            ("None", InputRouteDecision::None),
        ];
        for (name, decision) in expected {
            assert_eq!(route_decision_from_name(name), Some(decision));
            assert_eq!(decision.name(), name);
        }
        for unknown in [
            "",
            "gui",
            "selectworld",
            "select_world",
            "0",
            "Bogus",
            "SelectWorld ",
        ] {
            assert_eq!(route_decision_from_name(unknown), None, "{unknown:?}");
        }
        Ok(())
    }
}
