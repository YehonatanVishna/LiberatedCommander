// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::fmt;

use godot::builtin::{Color, GString, Vector3};
use godot::classes::{
    AnimationPlayer, INode3D, Material, MeshInstance3D, Node3D, PackedScene, Shader, ShaderMaterial,
};
use godot::obj::{NewGd, WithBaseField};
use godot::prelude::*;
use godot::tools::try_load;

use lc_data::{GameDatabase, ObjectsTable};
use lc_math::{Angle, Fixed, FixedVec2};
use lc_sim::{
    ArmorId, BRAIN_DEFAULT_GUARD_RANGE_RAW, BRAIN_DEFAULT_VISION_RANGE_RAW, BrainConfigSnapshot,
    BrainOrderSnapshot, BrainSlotSnapshot, DamageableState, EntityId, EntityTransform,
    LocomotorKind, MAX_ENTITY_SLOTS, MotionSlotSnapshot, MotionWaypointSnapshot, PartitionGrid,
    TurretConfigSnapshot, TurretSlotSnapshot, World,
};

use crate::SimRoot;
use crate::camera_rig::parse_plain_decimal_f64;
use crate::data_catalog::DataCatalog;

pub const MAX_VIEW_SLOTS: usize = MAX_ENTITY_SLOTS;
pub const VIEW_TEAM_COLOR_SHADER_PATH: &str = "res://shaders/team_color.gdshader";
pub const DEBUG_SCENARIO_ENTITY_COUNT: usize = 4;
pub const VIEW_ANIM_IDLE: &str = "Idle";
pub const VIEW_ANIM_WALK: &str = "Walk";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ViewSyncError {
    InvalidCatalog,
}

impl fmt::Display for ViewSyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCatalog => f.write_str("invalid view sync catalog"),
        }
    }
}

impl std::error::Error for ViewSyncError {}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewTemplateDef {
    pub template_index: u16,
    pub template_name: String,
    pub model_name: String,
    pub model_glb: String,
    pub model_path: String,
    pub has_turret: bool,
    pub turret_pivot: String,
    pub pitch_pivot: String,
    pub muzzle_names: Vec<String>,
    pub animated: bool,
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewCatalog {
    templates: Vec<ViewTemplateDef>,
    team_colors: Vec<[u8; 3]>,
}

impl ViewCatalog {
    pub fn from_database(db: &GameDatabase) -> Result<Self, ViewSyncError> {
        Self::from_tables(&db.objects, &db.factions.multiplayer_colors)
    }

    pub fn from_tables(
        objects: &ObjectsTable,
        colors: &[lc_data::MultiplayerColorDef],
    ) -> Result<Self, ViewSyncError> {
        if colors.is_empty() {
            return Err(ViewSyncError::InvalidCatalog);
        }
        let mut team_colors = Vec::with_capacity(colors.len());
        for color in colors {
            team_colors.push(color.rgb);
        }
        let mut templates = Vec::new();
        for (index, (name, obj)) in objects.objects.iter().enumerate() {
            let template_index = u16::try_from(index).map_err(|_| ViewSyncError::InvalidCatalog)?;
            let scale =
                parse_plain_decimal_f64(&obj.scale).map_err(|_| ViewSyncError::InvalidCatalog)?;
            if !scale.is_finite() || scale <= 0.0 {
                return Err(ViewSyncError::InvalidCatalog);
            }
            let model_glb = obj.model_glb.clone().unwrap_or_default();
            let model_path = if model_glb.is_empty() {
                String::new()
            } else {
                format!("res://assets/{model_glb}")
            };
            let has_turret = obj.weapon_mount.has_turret;
            let turret_pivot = obj.weapon_mount.turret_pivot.clone().unwrap_or_default();
            let pitch_pivot = obj.weapon_mount.pitch_pivot.clone().unwrap_or_default();
            let muzzle_names = obj
                .weapon_mount
                .muzzle_pivots
                .iter()
                .map(|pivot| pivot.name.clone())
                .collect();
            let animated = obj.model.starts_with("ui_");
            templates.push(ViewTemplateDef {
                template_index,
                template_name: name.clone(),
                model_name: obj.model.clone(),
                model_glb,
                model_path,
                has_turret,
                turret_pivot,
                pitch_pivot,
                muzzle_names,
                animated,
                scale,
            });
        }
        Ok(Self {
            templates,
            team_colors,
        })
    }

    pub fn templates(&self) -> &[ViewTemplateDef] {
        &self.templates
    }

    pub fn template(&self, template_index: u16) -> Option<&ViewTemplateDef> {
        self.templates.get(usize::from(template_index))
    }

    pub fn template_index_for_name(&self, template_name: &str) -> Option<u16> {
        self.templates
            .iter()
            .find(|template| template.template_name == template_name)
            .map(|template| template.template_index)
    }

    pub fn team_colors(&self) -> &[[u8; 3]] {
        &self.team_colors
    }

    pub fn team_color_rgb(&self, owner: u32) -> Option<[u8; 3]> {
        let index = usize::try_from(owner).ok()? % self.team_colors.len();
        self.team_colors.get(index).copied()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderEntitySample {
    pub id: EntityId,
    pub template_index: u16,
    pub owner: u32,
    pub world_x: f64,
    pub world_y: f64,
    pub altitude: f64,
    pub yaw_rad: f64,
    pub turret_rel_yaw_rad: f64,
    pub turret_pitch_rad: f64,
    pub speed_raw: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewPose {
    pub position: [f64; 3],
    pub yaw_rad: f64,
    pub turret_rel_yaw_rad: f64,
    pub turret_pitch_rad: f64,
}

pub fn clamp_view_alpha(alpha: f64) -> f64 {
    if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub fn sage_to_godot(x: f64, y: f64, z: f64) -> [f64; 3] {
    [x, z, -y]
}

pub fn interpolate_angle_rad(from: f64, to: f64, alpha: f64) -> f64 {
    let a = clamp_view_alpha(alpha);
    let delta =
        (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    from + delta * a
}

pub fn interpolate_pose(previous: &ViewPose, current: &ViewPose, alpha: f64) -> ViewPose {
    let a = clamp_view_alpha(alpha);
    ViewPose {
        position: [
            previous.position[0] + (current.position[0] - previous.position[0]) * a,
            previous.position[1] + (current.position[1] - previous.position[1]) * a,
            previous.position[2] + (current.position[2] - previous.position[2]) * a,
        ],
        yaw_rad: interpolate_angle_rad(previous.yaw_rad, current.yaw_rad, a),
        turret_rel_yaw_rad: interpolate_angle_rad(
            previous.turret_rel_yaw_rad,
            current.turret_rel_yaw_rad,
            a,
        ),
        turret_pitch_rad: interpolate_angle_rad(
            previous.turret_pitch_rad,
            current.turret_pitch_rad,
            a,
        ),
    }
}

pub fn sample_world_entities(world: &World) -> Vec<RenderEntitySample> {
    let mut samples = Vec::new();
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
        let yaw_rad = f64::from(transform.yaw().to_raw()) * (std::f64::consts::TAU / 65536.0);
        let (turret_rel_yaw_rad, turret_pitch_rad) = match world.entity_turret(id) {
            Some(turret) => (
                f64::from(turret.yaw().to_raw()) * (std::f64::consts::TAU / 65536.0),
                f64::from(turret.pitch_raw()) * (std::f64::consts::TAU / 65536.0),
            ),
            None => (0.0, 0.0),
        };
        let speed_raw = world
            .entity_motion(id)
            .map(|motion| motion.current_speed().to_raw())
            .unwrap_or(0);
        samples.push(RenderEntitySample {
            id,
            template_index,
            owner,
            world_x,
            world_y,
            altitude,
            yaw_rad,
            turret_rel_yaw_rad,
            turret_pitch_rad,
            speed_raw,
        });
    }
    samples
}

pub fn view_animation_for_speed(speed_raw: i32) -> &'static str {
    if speed_raw > 0 {
        VIEW_ANIM_WALK
    } else {
        VIEW_ANIM_IDLE
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewSlotState {
    pub id: EntityId,
    pub template_index: u16,
    pub owner: u32,
    pub speed_raw: i32,
    pub previous: ViewPose,
    pub current: ViewPose,
}

impl ViewSlotState {
    pub fn interpolated_pose(&self, alpha: f64) -> ViewPose {
        interpolate_pose(&self.previous, &self.current, alpha)
    }

    pub fn animation_name(&self) -> &'static str {
        view_animation_for_speed(self.speed_raw)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewSyncDelta {
    pub added: Vec<EntityId>,
    pub removed: Vec<EntityId>,
    pub retemplated: Vec<EntityId>,
    pub recolored: Vec<EntityId>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewSyncCore {
    slots: Vec<Option<ViewSlotState>>,
}

impl ViewSyncCore {
    pub fn new() -> Self {
        Self { slots: Vec::new() }
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn slot(&self, slot: u32) -> Option<&ViewSlotState> {
        usize::try_from(slot)
            .ok()
            .and_then(|index| self.slots.get(index))
            .and_then(|slot| slot.as_ref())
    }

    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn clear(&mut self) {
        self.slots.clear();
    }

    pub fn sync_samples(&mut self, samples: &[RenderEntitySample]) -> ViewSyncDelta {
        let mut delta = ViewSyncDelta::default();

        let mut max_slot: u32 = 0;
        let mut valid_samples: Vec<RenderEntitySample> = Vec::new();
        for sample in samples {
            let slot = sample.id.slot();
            if slot >= MAX_VIEW_SLOTS as u32 {
                continue;
            }
            if slot + 1 > max_slot {
                max_slot = slot + 1;
            }
            valid_samples.push(sample.clone());
        }

        let requested_len = usize::try_from(max_slot).unwrap_or(0).min(MAX_VIEW_SLOTS);
        let new_len = self.slots.len().max(requested_len);
        let new_len = new_len.min(MAX_VIEW_SLOTS);

        let mut incoming: Vec<Option<RenderEntitySample>> = vec![None; new_len];
        for sample in &valid_samples {
            let slot = sample.id.slot() as usize;
            if slot < incoming.len() {
                incoming[slot] = Some(sample.clone());
            }
        }

        if self.slots.len() < new_len {
            self.slots.resize(new_len, None);
        }

        for slot_index in 0..new_len {
            let old_state = self.slots[slot_index].clone();
            let new_sample = incoming[slot_index].clone();
            match (old_state, new_sample) {
                (None, None) => {}
                (None, Some(sample)) => {
                    delta.added.push(sample.id);
                    let pose = pose_from_sample(&sample);
                    self.slots[slot_index] = Some(ViewSlotState {
                        id: sample.id,
                        template_index: sample.template_index,
                        owner: sample.owner,
                        speed_raw: sample.speed_raw,
                        previous: pose.clone(),
                        current: pose,
                    });
                }
                (Some(old), None) => {
                    delta.removed.push(old.id);
                    self.slots[slot_index] = None;
                }
                (Some(old), Some(sample)) if old.id != sample.id => {
                    delta.removed.push(old.id);
                    delta.added.push(sample.id);
                    let pose = pose_from_sample(&sample);
                    self.slots[slot_index] = Some(ViewSlotState {
                        id: sample.id,
                        template_index: sample.template_index,
                        owner: sample.owner,
                        speed_raw: sample.speed_raw,
                        previous: pose.clone(),
                        current: pose,
                    });
                }
                (Some(old), Some(sample)) if old.template_index != sample.template_index => {
                    delta.retemplated.push(sample.id);
                    let pose = pose_from_sample(&sample);
                    self.slots[slot_index] = Some(ViewSlotState {
                        id: sample.id,
                        template_index: sample.template_index,
                        owner: sample.owner,
                        speed_raw: sample.speed_raw,
                        previous: pose.clone(),
                        current: pose,
                    });
                }
                (Some(mut old), Some(sample)) => {
                    if old.owner != sample.owner {
                        delta.recolored.push(sample.id);
                    }
                    let new_pose = pose_from_sample(&sample);
                    if new_pose != old.current {
                        old.previous = old.current.clone();
                        old.current = new_pose;
                    }
                    old.owner = sample.owner;
                    old.speed_raw = sample.speed_raw;
                    self.slots[slot_index] = Some(old);
                }
            }
        }

        delta
    }
}

fn pose_from_sample(sample: &RenderEntitySample) -> ViewPose {
    ViewPose {
        position: sage_to_godot(sample.world_x, sample.world_y, sample.altitude),
        yaw_rad: sample.yaw_rad,
        turret_rel_yaw_rad: sample.turret_rel_yaw_rad,
        turret_pitch_rad: sample.turret_pitch_rad,
    }
}

#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct ViewSync {
    core: ViewSyncCore,
    catalog: Option<ViewCatalog>,
    team_shader: Option<Gd<Shader>>,
    scene_overrides: BTreeMap<u16, Gd<PackedScene>>,
    loaded_scenes: BTreeMap<u16, Gd<PackedScene>>,
    views: Vec<Option<ViewInstance>>,
    pools: BTreeMap<u16, Vec<ViewInstance>>,
    last_error: String,
    base: Base<Node3D>,
}

struct ViewInstance {
    entity_id: EntityId,
    template_index: u16,
    root: Gd<Node3D>,
    model_root: Gd<Node3D>,
    turret: Option<Gd<Node3D>>,
    pitch: Option<Gd<Node3D>>,
    _muzzle_nodes: Vec<Gd<Node3D>>,
    anim_player: Option<Gd<AnimationPlayer>>,
    team_meshes: Vec<Gd<MeshInstance3D>>,
    team_material: Option<Gd<ShaderMaterial>>,
    current_animation: String,
}

#[godot_api]
impl INode3D for ViewSync {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            core: ViewSyncCore::new(),
            catalog: None,
            team_shader: None,
            scene_overrides: BTreeMap::new(),
            loaded_scenes: BTreeMap::new(),
            views: Vec::new(),
            pools: BTreeMap::new(),
            last_error: String::new(),
            base,
        }
    }

    fn process(&mut self, _delta: f64) {
        if self.catalog.is_none() {
            return;
        }
        if let Some(sim) = self.base().try_get_node_as::<SimRoot>("../SimRoot") {
            let _ = self.sync_from_sim(sim);
        }
    }
}

impl ViewSync {
    fn clear_views(&mut self) {
        for mut instance in self.views.drain(..).flatten() {
            if instance.root.is_instance_valid() {
                instance.root.queue_free();
            }
        }
        for pool in self.pools.values_mut() {
            for mut instance in pool.drain(..) {
                if instance.root.is_instance_valid() {
                    instance.root.queue_free();
                }
            }
        }
        self.pools.clear();
        self.core.clear();
        self.scene_overrides.clear();
        self.loaded_scenes.clear();
    }

    fn resolve_model_scene(
        &mut self,
        template: &ViewTemplateDef,
    ) -> Result<Gd<PackedScene>, String> {
        let template_index = template.template_index;
        if let Some(scene) = self.scene_overrides.get(&template_index).cloned() {
            return Ok(scene);
        }
        if let Some(scene) = self.loaded_scenes.get(&template_index).cloned() {
            return Ok(scene);
        }
        if template.model_path.is_empty() {
            return Err(format!(
                "failed to load model scene: {}",
                template.model_path
            ));
        }
        match try_load::<PackedScene>(&template.model_path) {
            Ok(scene) => {
                self.loaded_scenes.insert(template_index, scene.clone());
                Ok(scene)
            }
            Err(_) => Err(format!(
                "failed to load model scene: {}",
                template.model_path
            )),
        }
    }

    fn instantiate_instance(&mut self, template: &ViewTemplateDef) -> Result<ViewInstance, String> {
        let scene = self.resolve_model_scene(template)?;
        let node = scene.instantiate().ok_or_else(|| {
            format!(
                "failed to instantiate model scene: {}",
                template.template_name
            )
        })?;
        let mut root = node
            .try_cast::<Node3D>()
            .map_err(|_| format!("model scene root is not Node3D: {}", template.template_name))?;

        root.set_visible(false);
        self.base_mut().add_child(&root);

        let mut turret = None;
        let mut pitch = None;
        if template.has_turret {
            let turret_node = root
                .find_child_ex(&template.turret_pivot)
                .recursive(true)
                .owned(false)
                .done()
                .ok_or_else(|| {
                    root.queue_free();
                    format!("model missing turret node: {}", template.template_name)
                })?;
            let pitch_node = root
                .find_child_ex(&template.pitch_pivot)
                .recursive(true)
                .owned(false)
                .done()
                .ok_or_else(|| {
                    root.queue_free();
                    format!("model missing turret node: {}", template.template_name)
                })?;
            let turret_cast = turret_node.try_cast::<Node3D>().map_err(|_| {
                root.queue_free();
                format!("model missing turret node: {}", template.template_name)
            })?;
            let pitch_cast = pitch_node.try_cast::<Node3D>().map_err(|_| {
                root.queue_free();
                format!("model missing turret node: {}", template.template_name)
            })?;
            turret = Some(turret_cast);
            pitch = Some(pitch_cast);
        }

        let mut muzzle_nodes = Vec::new();
        for muzzle in &template.muzzle_names {
            if let Some(node) = root
                .find_child_ex(muzzle.as_str())
                .recursive(true)
                .owned(false)
                .done()
                && let Ok(cast) = node.try_cast::<Node3D>()
            {
                muzzle_nodes.push(cast);
            }
        }

        let mut anim_player = None;
        let mut current_animation = String::new();
        if template.animated {
            let player_node = root
                .find_child_ex("AnimationPlayer")
                .recursive(true)
                .owned(false)
                .done()
                .ok_or_else(|| {
                    root.queue_free();
                    format!("model missing AnimationPlayer: {}", template.template_name)
                })?;
            let mut player = player_node.try_cast::<AnimationPlayer>().map_err(|_| {
                root.queue_free();
                format!("model missing AnimationPlayer: {}", template.template_name)
            })?;
            if player.has_animation(VIEW_ANIM_IDLE) {
                player.play_ex().name(VIEW_ANIM_IDLE).done();
                current_animation = VIEW_ANIM_IDLE.to_string();
            }
            anim_player = Some(player);
        }

        let mut team_meshes = Vec::new();
        let mesh_nodes = root
            .find_children_ex("*")
            .type_("MeshInstance3D")
            .recursive(true)
            .owned(false)
            .done();
        let mut shader_material: Option<Gd<ShaderMaterial>> = None;
        for mesh_node in mesh_nodes.iter_shared() {
            let Ok(mut mesh_instance) = mesh_node.try_cast::<MeshInstance3D>() else {
                continue;
            };
            let mut mesh_has_house_surface = false;
            if let Some(mesh) = mesh_instance.get_mesh() {
                let surface_count = mesh.get_surface_count();
                for surface in 0..surface_count {
                    let is_house = mesh
                        .surface_get_material(surface)
                        .map(|material| material.get_name().to_string().starts_with("HOUSECOLOR_"))
                        .unwrap_or(false);
                    if is_house {
                        mesh_has_house_surface = true;
                        if shader_material.is_none() {
                            let mut material = ShaderMaterial::new_gd();
                            if let Some(shader) = self.team_shader.clone() {
                                material.set_shader(&shader);
                            }
                            shader_material = Some(material);
                        }
                        if let Some(material) = shader_material.clone() {
                            mesh_instance.set_surface_override_material(
                                surface,
                                &material.upcast::<Material>(),
                            );
                        }
                    }
                }
            }
            if mesh_has_house_surface {
                team_meshes.push(mesh_instance.clone());
            }
        }

        Ok(ViewInstance {
            entity_id: EntityId::new(0, 0),
            template_index: template.template_index,
            root: root.clone(),
            model_root: root,
            turret,
            pitch,
            _muzzle_nodes: muzzle_nodes,
            anim_player,
            team_meshes,
            team_material: shader_material.clone(),
            current_animation,
        })
    }

    fn release_to_pool(&mut self, mut instance: ViewInstance) {
        if !instance.root.is_instance_valid() {
            return;
        }
        let template_index = instance.template_index;
        instance.root.set_visible(false);
        let counter = self
            .pools
            .get(&template_index)
            .map_or(0usize, |pool| pool.len());
        instance
            .root
            .set_name(format!("Pool_{}_{}", template_index, counter).as_str());
        if let Some(player) = instance.anim_player.as_mut() {
            player.stop();
        }
        instance.current_animation.clear();
        self.pools.entry(template_index).or_default().push(instance);
    }

    fn set_team_color_for_instance(instance: &mut ViewInstance, color_rgb: Option<[u8; 3]>) {
        let Some(rgb) = color_rgb else {
            return;
        };
        if instance.team_material.is_none() {
            return;
        }
        let color = Color::from_rgb(
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
        );
        for mesh in &instance.team_meshes {
            let mut mesh = mesh.clone();
            if !mesh.is_instance_valid() {
                continue;
            }
            mesh.set_instance_shader_parameter("team_color", &color.to_variant());
        }
    }
}

#[godot_api]
impl ViewSync {
    #[func]
    pub fn configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool {
        let view_catalog = {
            let catalog_ref = catalog.bind();
            match catalog_ref.database() {
                None => {
                    self.last_error = "data catalog has no loaded database".to_string();
                    return false;
                }
                Some(db) => match ViewCatalog::from_database(db) {
                    Ok(catalog) => catalog,
                    Err(_) => {
                        self.last_error = "invalid view sync catalog".to_string();
                        return false;
                    }
                },
            }
        };

        let shader = match try_load::<Shader>(VIEW_TEAM_COLOR_SHADER_PATH) {
            Ok(shader) => shader,
            Err(_) => {
                self.last_error = "team color shader not found".to_string();
                return false;
            }
        };

        self.clear_views();
        self.catalog = Some(view_catalog);
        self.team_shader = Some(shader);
        self.last_error.clear();
        true
    }

    #[func]
    pub fn register_model_scene(&mut self, template_name: GString, scene: Gd<PackedScene>) -> bool {
        let name = template_name.to_string();
        let Some(catalog) = self.catalog.as_ref() else {
            self.last_error = "view sync catalog is not configured".to_string();
            return false;
        };
        let Some(template_index) = catalog.template_index_for_name(&name) else {
            self.last_error = format!("view template not found: {name}");
            return false;
        };
        let _ = template_index;
        // Re-lookup to ensure valid template exists.
        if catalog.template(template_index).is_none() {
            self.last_error = format!("view template not found: {name}");
            return false;
        }
        self.scene_overrides.insert(template_index, scene);
        self.last_error.clear();
        true
    }

    #[func]
    pub fn sync_from_sim(&mut self, sim: Gd<SimRoot>) -> bool {
        let Some(catalog) = self.catalog.clone() else {
            self.last_error = "view sync catalog is not configured".to_string();
            return false;
        };

        let (samples, alpha) = {
            let sim_ref = sim.bind();
            (
                sample_world_entities(sim_ref.world()),
                sim_ref.get_render_alpha(),
            )
        };

        for sample in &samples {
            if catalog.template(sample.template_index).is_none() {
                self.last_error =
                    format!("unknown entity template index: {}", sample.template_index);
                return false;
            }
        }

        for sample in &samples {
            let slot = sample.id.slot();
            if slot as usize >= MAX_VIEW_SLOTS {
                continue;
            }
            let old_state = self.core.slot(slot);
            let needs_scene = match old_state {
                None => true,
                Some(old) if old.id != sample.id => true,
                Some(old) if old.template_index != sample.template_index => true,
                _ => false,
            };
            if needs_scene {
                let Some(template) = catalog.template(sample.template_index) else {
                    self.last_error =
                        format!("unknown entity template index: {}", sample.template_index);
                    return false;
                };
                if let Err(error) = self.resolve_model_scene(template) {
                    self.last_error = error;
                    return false;
                }
            }
        }

        let delta = self.core.sync_samples(&samples);

        for id in &delta.removed {
            let slot = id.slot() as usize;
            if slot < self.views.len()
                && let Some(instance) = self.views[slot].take()
            {
                self.release_to_pool(instance);
            }
        }

        while self.views.len() < self.core.slot_count() {
            self.views.push(None);
        }
        if self.views.len() > self.core.slot_count() {
            self.views.truncate(self.core.slot_count());
        }

        let mut acquired_slots: Vec<usize> = Vec::new();
        for slot in 0..self.core.slot_count() {
            let Some(state) = self.core.slot(slot as u32).cloned() else {
                continue;
            };
            let needs_acquire = match &self.views[slot] {
                None => true,
                Some(instance) => {
                    instance.template_index != state.template_index
                        || instance.entity_id != state.id
                }
            };
            if !needs_acquire {
                continue;
            }
            if let Some(old_instance) = self.views[slot].take() {
                self.release_to_pool(old_instance);
            }

            let pooled = if let Some(pool) = self.pools.get_mut(&state.template_index) {
                pool.pop()
            } else {
                None
            };
            let mut instance = match pooled {
                Some(pooled) if pooled.root.is_instance_valid() => pooled,
                Some(_) => {
                    let Some(template) = catalog.template(state.template_index) else {
                        self.last_error =
                            format!("unknown entity template index: {}", state.template_index);
                        return false;
                    };
                    match self.instantiate_instance(template) {
                        Ok(instance) => instance,
                        Err(error) => {
                            self.last_error = error;
                            return false;
                        }
                    }
                }
                None => {
                    let Some(template) = catalog.template(state.template_index) else {
                        self.last_error =
                            format!("unknown entity template index: {}", state.template_index);
                        return false;
                    };
                    match self.instantiate_instance(template) {
                        Ok(instance) => instance,
                        Err(error) => {
                            self.last_error = error;
                            return false;
                        }
                    }
                }
            };
            instance.entity_id = state.id;
            instance.template_index = state.template_index;
            instance.root.set_name(format!("View_{}", slot).as_str());
            instance.root.set_visible(true);
            instance.current_animation.clear();
            self.views[slot] = Some(instance);
            acquired_slots.push(slot);
        }

        let catalog_clone = catalog.clone();
        for slot in 0..self.core.slot_count() {
            let Some(state) = self.core.slot(slot as u32).cloned() else {
                continue;
            };
            let color_rgb = catalog.team_color_rgb(state.owner);
            let Some(instance) = self.views[slot].as_mut() else {
                continue;
            };
            let pose = state.interpolated_pose(alpha);
            instance.model_root.set_position(Vector3::new(
                pose.position[0] as f32,
                pose.position[1] as f32,
                pose.position[2] as f32,
            ));
            instance
                .model_root
                .set_rotation(Vector3::new(0.0, pose.yaw_rad as f32, 0.0));
            if let Some(turret) = instance.turret.as_mut() {
                turret.set_rotation(Vector3::new(0.0, pose.turret_rel_yaw_rad as f32, 0.0));
            }
            if let Some(pitch) = instance.pitch.as_mut() {
                pitch.set_rotation(Vector3::new(0.0, 0.0, pose.turret_pitch_rad as f32));
            }

            let apply_color = acquired_slots.contains(&slot) || delta.recolored.contains(&state.id);
            if apply_color {
                Self::set_team_color_for_instance(instance, color_rgb);
            }

            if let Some(template) = catalog_clone.template(instance.template_index)
                && template.animated
                && let Some(player) = instance.anim_player.as_mut()
            {
                let wanted = state.animation_name();
                if wanted != instance.current_animation && player.has_animation(wanted) {
                    player.play_ex().name(wanted).done();
                    instance.current_animation = wanted.to_string();
                }
            }
        }

        self.last_error.clear();
        true
    }

    #[func]
    pub fn has_catalog(&self) -> bool {
        self.catalog.is_some()
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    #[func]
    pub fn get_active_view_count(&self) -> i64 {
        i64::try_from(self.views.iter().filter(|view| view.is_some()).count()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_pooled_view_count(&self) -> i64 {
        i64::try_from(self.pools.values().map(|pool| pool.len()).sum::<usize>()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_entity_slot_active(&self, entity_slot: i64) -> bool {
        if entity_slot < 0 {
            return false;
        }
        let Ok(slot) = usize::try_from(entity_slot) else {
            return false;
        };
        slot < self.views.len() && self.views[slot].is_some()
    }

    #[func]
    pub fn get_entity_slot_owner(&self, entity_slot: i64) -> i64 {
        if entity_slot < 0 {
            return 0;
        }
        let Ok(slot) = usize::try_from(entity_slot) else {
            return 0;
        };
        let Ok(slot_u32) = u32::try_from(slot) else {
            return 0;
        };
        self.core
            .slot(slot_u32)
            .map(|state| i64::from(state.owner))
            .unwrap_or(0)
    }
}

pub fn build_debug_world(base_world: &World, objects: &ObjectsTable) -> Result<World, String> {
    if base_world.alive_entity_count() != 0 {
        return Err("debug base world is not empty".to_string());
    }

    let mut snap = base_world.to_snapshot();

    snap.entities.slots = vec![
        lc_sim::EntitySlotSnapshot {
            generation: 1,
            alive: true,
        };
        4
    ];
    snap.entities.free_list = Vec::new();

    snap.components.slots = vec![None; 4];
    snap.motions.slots = vec![None; 4];
    snap.physics.slots = vec![None; 4];
    snap.weapons.slots = vec![None; 4];
    snap.turrets.slots = vec![None; 4];
    snap.brains.slots = vec![
        Some(BrainSlotSnapshot {
            owner_generation: 1,
            config: BrainConfigSnapshot {
                vision_range_raw: BRAIN_DEFAULT_VISION_RANGE_RAW,
                guard_range_raw: BRAIN_DEFAULT_GUARD_RANGE_RAW,
                auto_acquire: true,
                can_move: true,
                weapon_slot: 0,
            },
            order: BrainOrderSnapshot::Idle,
            acquired_target: None,
        }),
        Some(BrainSlotSnapshot {
            owner_generation: 1,
            config: BrainConfigSnapshot {
                vision_range_raw: BRAIN_DEFAULT_VISION_RANGE_RAW,
                guard_range_raw: BRAIN_DEFAULT_GUARD_RANGE_RAW,
                auto_acquire: true,
                can_move: true,
                weapon_slot: 0,
            },
            order: BrainOrderSnapshot::Idle,
            acquired_target: None,
        }),
        Some(BrainSlotSnapshot {
            owner_generation: 1,
            config: BrainConfigSnapshot {
                vision_range_raw: BRAIN_DEFAULT_VISION_RANGE_RAW,
                guard_range_raw: BRAIN_DEFAULT_GUARD_RANGE_RAW,
                auto_acquire: true,
                can_move: true,
                weapon_slot: 0,
            },
            order: BrainOrderSnapshot::MoveTo {
                x: 950 << 16,
                y: 900 << 16,
            },
            acquired_target: None,
        }),
        Some(BrainSlotSnapshot {
            owner_generation: 1,
            config: BrainConfigSnapshot {
                vision_range_raw: BRAIN_DEFAULT_VISION_RANGE_RAW,
                guard_range_raw: BRAIN_DEFAULT_GUARD_RANGE_RAW,
                auto_acquire: true,
                can_move: true,
                weapon_slot: 0,
            },
            order: BrainOrderSnapshot::Idle,
            acquired_target: None,
        }),
    ];
    snap.lifecycles.slots = vec![None; 4];
    snap.vision.slots = vec![None; 4];

    let template_index = |name: &str| -> Result<u16, String> {
        let position = objects
            .objects
            .keys()
            .position(|key| key == name)
            .ok_or_else(|| format!("debug template not found: {name}"))?;
        u16::try_from(position).map_err(|_| format!("debug template index overflow: {name}"))
    };

    fn parse_health(value: &str, template_name: &str) -> Result<i32, String> {
        if value.is_empty() {
            return Err(format!("debug template health invalid: {template_name}"));
        }
        let bytes = value.as_bytes();
        if !bytes.iter().all(|byte| byte.is_ascii_digit()) {
            return Err(format!("debug template health invalid: {template_name}"));
        }
        if bytes.len() > 1 && bytes[0] == b'0' {
            return Err(format!("debug template health invalid: {template_name}"));
        }
        let parsed: i32 = value
            .parse()
            .map_err(|_| format!("debug template health invalid: {template_name}"))?;
        if parsed <= 0 {
            return Err(format!("debug template health invalid: {template_name}"));
        }
        Ok(parsed)
    }

    let entity_specs: [(usize, &str, u32, i32, i32, i32, u16); 4] = [
        (0, "CoalitionMBT", 0, 800, 800, 0, 0),
        (1, "SyndicateMBT", 1, 900, 800, 0, 16384),
        (2, "CoalitionAssaultTrooper", 0, 850, 900, 0, 0),
        (3, "SyndicateShockTrooper", 1, 950, 900, 0, 32768),
    ];

    let mut components_slots: Vec<Option<lc_sim::EntitySlotComponentsSnapshot>> = vec![None; 4];

    for spec in entity_specs {
        let (slot, name, owner, x, y, altitude, yaw_raw) = spec;
        let index = template_index(name)?;
        let object = objects
            .objects
            .get(name)
            .ok_or_else(|| format!("debug template not found: {name}"))?;
        let max_hp = parse_health(&object.max_health, name)?;
        let initial_hp = parse_health(&object.initial_health, name)?;
        let armor_id = match &object.armor {
            None => ArmorId::ArmorDefault,
            Some(armor_name) => ArmorId::ALL
                .iter()
                .copied()
                .find(|armor| armor.as_str() == armor_name.as_str())
                .ok_or_else(|| format!("debug template armor invalid: {}", armor_name.as_str()))?,
        };
        let damageable = DamageableState::new(
            Fixed::from_int(max_hp),
            Fixed::from_int(initial_hp),
            armor_id,
        )
        .map_err(|_| format!("debug template health invalid: {name}"))?;
        components_slots[slot] = Some(lc_sim::EntitySlotComponentsSnapshot {
            transform: EntityTransform::new(
                FixedVec2::new(Fixed::from_int(x), Fixed::from_int(y)),
                Fixed::from_int(altitude),
                Angle::from_raw(yaw_raw),
            )
            .to_snapshot(),
            owner,
            template_index: index,
            health: damageable.to_snapshot(),
        });
    }

    snap.components.slots = components_slots;

    snap.motions.slots = vec![None; 4];
    snap.motions.slots[2] = Some(MotionSlotSnapshot {
        owner_generation: 1,
        locomotor_code: LocomotorKind::Infantry.code(),
        current_speed: Fixed::from_int(1).to_raw(),
        waypoints: vec![MotionWaypointSnapshot {
            x: 950 << 16,
            y: 900 << 16,
        }],
    });

    snap.turrets.slots = vec![None; 4];
    snap.turrets.slots[1] = Some(TurretSlotSnapshot {
        owner_generation: 1,
        config: TurretConfigSnapshot {
            turn_rate_raw: 1092,
            pitch_rate_raw: 546,
            allows_pitch: true,
            natural_yaw: 0,
            natural_pitch_raw: 0,
            min_pitch_raw: 0,
            max_pitch_raw: 16384,
            recenter_delay_ticks: 60,
            align_tolerance_raw: 365,
        },
        yaw: 8192,
        pitch_raw: 4096,
        mode: 2,
        target: None,
        hold_ticks: 60,
        aligned: false,
    });

    let mut partition = PartitionGrid::new();
    let positions: [(i32, i32); 4] = [(800, 800), (900, 800), (850, 900), (950, 900)];
    for (slot, (x, y)) in positions.iter().enumerate() {
        let id = EntityId::new(slot as u32, 1);
        let position = FixedVec2::new(Fixed::from_int(*x), Fixed::from_int(*y));
        partition
            .insert(id, position)
            .map_err(|error| format!("debug partition insert failed: {error}"))?;
    }
    snap.partition = partition.to_snapshot();

    World::from_snapshot(&snap).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lc_data::{FactionsTable, MapData, ObjectsTable};
    use lc_sim::{TurretMode, World as SimWorld, partition_cell_of};

    fn expect_err_message(result: Result<SimWorld, String>) -> Result<String, String> {
        match result {
            Ok(_) => Err("expected error".to_string()),
            Err(message) => Ok(message),
        }
    }

    const OBJECTS_BYTES: &[u8] = include_bytes!("../../lc-data/tests/fixtures/data/objects.data");
    const FACTIONS_BYTES: &[u8] = include_bytes!("../../lc-data/tests/fixtures/data/factions.data");
    const DUSTBOWL_BYTES: &[u8] =
        include_bytes!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data");

    fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) -> Result<(), String> {
        if !actual.is_finite() || (actual - expected).abs() > tolerance {
            return Err(format!(
                "{label}: expected {expected}, got {actual} (tolerance {tolerance})"
            ));
        }
        Ok(())
    }

    fn parse_objects() -> Result<ObjectsTable, String> {
        serde_json::from_slice(OBJECTS_BYTES).map_err(|error| error.to_string())
    }

    fn parse_factions() -> Result<FactionsTable, String> {
        serde_json::from_slice(FACTIONS_BYTES).map_err(|error| error.to_string())
    }

    fn parse_dustbowl() -> Result<MapData, String> {
        serde_json::from_slice(DUSTBOWL_BYTES).map_err(|error| error.to_string())
    }

    #[test]
    fn view_catalog_from_fixture_tables_maps_templates_and_team_colors() -> Result<(), String> {
        let objects = parse_objects()?;
        let factions = parse_factions()?;
        let catalog = ViewCatalog::from_tables(&objects, &factions.multiplayer_colors)
            .map_err(|error| error.to_string())?;
        assert_eq!(catalog.templates().len(), 92);
        assert_eq!(
            catalog.template_index_for_name("DefaultThingTemplate"),
            Some(27)
        );
        let default_template = catalog.template(27).ok_or("missing default template")?;
        assert_eq!(default_template.template_name, "DefaultThingTemplate");
        assert_eq!(default_template.model_glb, "");
        assert_eq!(default_template.model_path, "");
        let coalition_mbt = catalog.template(15).ok_or("missing CoalitionMBT")?;
        assert_eq!(
            coalition_mbt.model_path,
            "res://assets/models/uv_coa_mbt.glb"
        );
        assert!(coalition_mbt.has_turret);
        assert_eq!(coalition_mbt.turret_pivot, "TURRET");
        assert_eq!(coalition_mbt.pitch_pivot, "PITCH");
        assert_eq!(coalition_mbt.muzzle_names, vec!["MUZZLEFX01".to_string()]);
        assert!(!coalition_mbt.animated);
        assert_eq!(coalition_mbt.scale, 1.0);
        assert_eq!(
            catalog
                .template(75)
                .ok_or("missing SyndicateMBT")?
                .template_name,
            "SyndicateMBT"
        );
        let infantry = catalog
            .template(7)
            .ok_or("missing CoalitionAssaultTrooper")?;
        assert!(infantry.animated);
        assert!(!infantry.has_turret);
        assert_eq!(infantry.model_path, "res://assets/models/ui_coa_inf.glb");
        assert_eq!(
            catalog
                .template(80)
                .ok_or("missing SyndicateShockTrooper")?
                .template_name,
            "SyndicateShockTrooper"
        );
        assert_eq!(catalog.team_colors().len(), 8);
        assert_eq!(catalog.team_color_rgb(0), Some([235, 195, 52]));
        assert_eq!(catalog.team_color_rgb(1), Some([210, 55, 55]));
        assert_eq!(catalog.team_color_rgb(2), Some([56, 128, 225]));
        assert_eq!(catalog.team_color_rgb(8), Some([235, 195, 52]));
        assert_eq!(catalog.team_color_rgb(9), Some([210, 55, 55]));
        assert_eq!(catalog.template_index_for_name("CoalitionMBT"), Some(15));
        Ok(())
    }

    #[test]
    fn view_catalog_rejects_invalid_scale_and_missing_colors() -> Result<(), String> {
        let objects = parse_objects()?;
        let factions = parse_factions()?;
        for bad in ["0", "-1", "1e2", "abc"] {
            let mut cloned = objects.clone();
            if let Some(object) = cloned.objects.get_mut("CoalitionMBT") {
                object.scale = bad.to_string();
            }
            let result = ViewCatalog::from_tables(&cloned, &factions.multiplayer_colors);
            assert_eq!(result, Err(ViewSyncError::InvalidCatalog));
        }
        let result = ViewCatalog::from_tables(&objects, &[]);
        assert_eq!(result, Err(ViewSyncError::InvalidCatalog));
        assert!(ViewCatalog::from_tables(&objects, &factions.multiplayer_colors).is_ok());
        assert_eq!(
            ViewSyncError::InvalidCatalog.to_string(),
            "invalid view sync catalog"
        );
        Ok(())
    }

    #[test]
    fn debug_world_builds_expected_four_entities_and_columns() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let base = SimWorld::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        assert_eq!(base.alive_entity_count(), 0);
        let objects = parse_objects()?;
        let world = build_debug_world(&base, &objects).map_err(|error| error.to_string())?;
        let ids: Vec<EntityId> = world.live_entities().collect();
        assert_eq!(
            ids,
            vec![
                EntityId::new(0, 1),
                EntityId::new(1, 1),
                EntityId::new(2, 1),
                EntityId::new(3, 1)
            ]
        );
        assert_eq!(world.entity_template_index(ids[0]), Some(15));
        assert_eq!(world.entity_template_index(ids[1]), Some(75));
        assert_eq!(world.entity_template_index(ids[2]), Some(7));
        assert_eq!(world.entity_template_index(ids[3]), Some(80));
        assert_eq!(world.entity_owner(ids[0]), Some(0));
        assert_eq!(world.entity_owner(ids[1]), Some(1));
        assert_eq!(world.entity_owner(ids[2]), Some(0));
        assert_eq!(world.entity_owner(ids[3]), Some(1));

        let t0 = world
            .entity_transform(ids[0])
            .ok_or("missing transform 0")?;
        assert_eq!(t0.position().x.to_raw(), 800 << 16);
        assert_eq!(t0.position().y.to_raw(), 800 << 16);
        assert_eq!(t0.altitude().to_raw(), 0);
        assert_eq!(t0.yaw().to_raw(), 0);
        let t1 = world
            .entity_transform(ids[1])
            .ok_or("missing transform 1")?;
        assert_eq!(t1.position().x.to_raw(), 900 << 16);
        assert_eq!(t1.position().y.to_raw(), 800 << 16);
        assert_eq!(t1.yaw().to_raw(), 16384);
        let t2 = world
            .entity_transform(ids[2])
            .ok_or("missing transform 2")?;
        assert_eq!(t2.position().x.to_raw(), 850 << 16);
        assert_eq!(t2.position().y.to_raw(), 900 << 16);
        let t3 = world
            .entity_transform(ids[3])
            .ok_or("missing transform 3")?;
        assert_eq!(t3.position().x.to_raw(), 950 << 16);
        assert_eq!(t3.position().y.to_raw(), 900 << 16);
        assert_eq!(t3.yaw().to_raw(), 32768);

        let h0 = world.entity_health(ids[0]).ok_or("missing health 0")?;
        assert_eq!(h0.max_hp().to_raw(), 31_457_280);
        assert_eq!(h0.current_hp().to_raw(), 31_457_280);
        assert_eq!(h0.armor_id(), ArmorId::ArmorVehicleMedium);
        let h1 = world.entity_health(ids[1]).ok_or("missing health 1")?;
        assert_eq!(h1.max_hp().to_raw(), 30_146_560);
        assert_eq!(h1.armor_id(), ArmorId::ArmorVehicleMedium);
        let h2 = world.entity_health(ids[2]).ok_or("missing health 2")?;
        assert_eq!(h2.max_hp().to_raw(), 7_864_320);
        assert_eq!(h2.armor_id(), ArmorId::ArmorInfantry);
        let h3 = world.entity_health(ids[3]).ok_or("missing health 3")?;
        assert_eq!(h3.max_hp().to_raw(), 7_208_960);
        assert_eq!(h3.armor_id(), ArmorId::ArmorInfantry);

        let turret = world.entity_turret(ids[1]).ok_or("missing turret")?;
        assert_eq!(turret.yaw().to_raw(), 8192);
        assert_eq!(turret.pitch_raw(), 4096);
        assert_eq!(turret.mode(), TurretMode::Holding);
        assert_eq!(turret.hold_ticks(), 60);
        assert_eq!(turret.config().turn_rate_raw, 1092);
        assert_eq!(turret.config().pitch_rate_raw, 546);
        assert!(turret.config().allows_pitch);

        let motion = world.entity_motion(ids[2]).ok_or("missing motion")?;
        assert_eq!(motion.current_speed().to_raw(), 65_536);
        assert_eq!(motion.waypoints().len(), 1);
        assert_eq!(motion.waypoints()[0].x.to_raw(), 950 << 16);
        assert_eq!(motion.waypoints()[0].y.to_raw(), 900 << 16);

        let expected_cells = [(20, 20), (22, 20), (21, 22), (23, 22)];
        for (index, (cell_x, cell_y)) in expected_cells.iter().enumerate() {
            let cell = world
                .partition()
                .cell_of(ids[index])
                .ok_or("missing partition cell")?;
            assert_eq!((cell.x, cell.y), (*cell_x, *cell_y));
        }

        assert_eq!(base.shroud(), world.shroud());
        assert_eq!(base.path_grid(), world.path_grid());

        let restored =
            SimWorld::from_snapshot(&world.to_snapshot()).map_err(|error| error.to_string())?;
        assert_eq!(restored.hash_state(), world.hash_state());
        Ok(())
    }

    #[test]
    fn debug_world_rejects_bad_inputs_and_leaves_base_unchanged() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let base = SimWorld::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        let objects = parse_objects()?;
        let before = base.to_snapshot();
        let world = build_debug_world(&base, &objects).map_err(|error| error.to_string())?;
        assert_eq!(base.to_snapshot(), before);

        let mut cloned_objects = objects.clone();
        cloned_objects.objects.remove("CoalitionMBT");
        let result = build_debug_world(&base, &cloned_objects);
        assert!(result.is_err());
        let message = expect_err_message(result)?;
        assert!(message.contains("debug template not found: CoalitionMBT"));

        let non_empty = build_debug_world(&world, &objects);
        assert!(non_empty.is_err());
        let message = expect_err_message(non_empty)?;
        assert!(message.contains("debug base world is not empty"));

        for bad in ["0", "abc", "-5", "+5"] {
            let mut cloned = objects.clone();
            if let Some(object) = cloned.objects.get_mut("CoalitionMBT") {
                object.max_health = bad.to_string();
            }
            let result = build_debug_world(&base, &cloned);
            assert!(result.is_err(), "max_health {bad} should fail");
            let message = expect_err_message(result)?;
            assert!(message.contains("debug template health invalid: CoalitionMBT"));
        }
        let bad = "abc";
        let mut cloned = objects.clone();
        if let Some(object) = cloned.objects.get_mut("CoalitionMBT") {
            object.initial_health = bad.to_string();
        }
        let result = build_debug_world(&base, &cloned);
        assert!(result.is_err());
        let message = expect_err_message(result)?;
        assert!(message.contains("debug template health invalid: CoalitionMBT"));
        let mut cloned = objects.clone();
        if let Some(object) = cloned.objects.get_mut("CoalitionMBT") {
            object.armor = Some(lc_data::ArmorId::from("NoSuchArmor".to_string()));
        }
        let result = build_debug_world(&base, &cloned);
        assert!(result.is_err());
        let message = expect_err_message(result)?;
        assert!(message.contains("debug template armor invalid: NoSuchArmor"));

        assert!(build_debug_world(&base, &objects).is_ok());
        Ok(())
    }

    #[test]
    fn sample_world_entities_converts_fixed_transforms_turrets_and_speed() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let base = SimWorld::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        let objects = parse_objects()?;
        let world = build_debug_world(&base, &objects).map_err(|error| error.to_string())?;
        let samples = sample_world_entities(&world);
        assert_eq!(samples.len(), 4);
        assert_eq!(samples[0].id, EntityId::new(0, 1));
        assert_eq!(samples[0].template_index, 15);
        assert_eq!(samples[0].owner, 0);
        assert_eq!(samples[0].world_x, 800.0);
        assert_eq!(samples[0].world_y, 800.0);
        assert_eq!(samples[0].altitude, 0.0);
        assert_eq!(samples[0].yaw_rad, 0.0);
        assert_eq!(samples[0].turret_rel_yaw_rad, 0.0);
        assert_eq!(samples[0].turret_pitch_rad, 0.0);
        assert_eq!(samples[0].speed_raw, 0);

        assert_eq!(samples[1].yaw_rad, std::f64::consts::PI / 2.0);
        assert_eq!(samples[1].turret_rel_yaw_rad, std::f64::consts::PI / 4.0);
        assert_eq!(samples[1].turret_pitch_rad, std::f64::consts::PI / 8.0);
        assert_close(
            samples[1].yaw_rad,
            std::f64::consts::PI / 2.0,
            1e-12,
            "sample yaw",
        )?;
        assert_close(
            samples[1].turret_rel_yaw_rad,
            std::f64::consts::PI / 4.0,
            1e-12,
            "sample turret yaw",
        )?;
        assert_close(
            samples[1].turret_pitch_rad,
            std::f64::consts::PI / 8.0,
            1e-12,
            "sample pitch",
        )?;
        assert_eq!(samples[1].speed_raw, 0);

        assert_eq!(samples[2].speed_raw, 65_536);
        assert_eq!(samples[2].turret_rel_yaw_rad, 0.0);

        assert_eq!(samples[3].yaw_rad, std::f64::consts::PI);

        assert_eq!(sage_to_godot(800.0, 800.0, 25.0), [800.0, 25.0, -800.0]);
        Ok(())
    }

    #[test]
    fn view_sync_core_tracks_added_removed_recolor_and_retemplate() -> Result<(), String> {
        let mut core = ViewSyncCore::new();
        let make_sample = |slot: u32, template: u16, owner: u32, x: f64| RenderEntitySample {
            id: EntityId::new(slot, 1),
            template_index: template,
            owner,
            world_x: x,
            world_y: 800.0,
            altitude: 0.0,
            yaw_rad: 0.0,
            turret_rel_yaw_rad: 0.0,
            turret_pitch_rad: 0.0,
            speed_raw: 0,
        };
        let samples: Vec<RenderEntitySample> = (0..4)
            .map(|slot| {
                make_sample(
                    slot,
                    if slot == 3 { 80 } else { 15 },
                    if slot == 1 { 1 } else { 0 },
                    800.0 + f64::from(slot) * 100.0,
                )
            })
            .collect();
        // adjust template for slot 2 to 7 for variety? keep as spec? Use 15 for 0,1? We'll just use provided.
        let delta = core.sync_samples(&samples);
        assert_eq!(delta.added.len(), 4);
        assert_eq!(core.active_count(), 4);
        let slot0 = core.slot(0).ok_or("missing slot 0")?;
        assert_eq!(slot0.current.position, [800.0, 0.0, -800.0]);
        assert_eq!(slot0.previous, slot0.current);

        let delta = core.sync_samples(&samples);
        assert!(
            delta.added.is_empty()
                && delta.removed.is_empty()
                && delta.retemplated.is_empty()
                && delta.recolored.is_empty()
        );

        let mut modified = samples.clone();
        modified[0].owner = 1;
        modified[3].template_index = 15;
        modified[2].world_x = 900.0;
        let delta = core.sync_samples(&modified);
        assert_eq!(delta.recolored, vec![EntityId::new(0, 1)]);
        assert_eq!(delta.retemplated, vec![EntityId::new(3, 1)]);
        assert!(delta.added.is_empty() && delta.removed.is_empty());
        let slot0 = core.slot(0).ok_or("missing slot 0")?;
        assert_eq!(slot0.current.position, [800.0, 0.0, -800.0]);
        let slot3 = core.slot(3).ok_or("missing slot 3")?;
        assert_eq!(slot3.previous, slot3.current);
        let slot2 = core.slot(2).ok_or("missing slot 2")?;
        assert_ne!(slot2.previous, slot2.current);

        let mut removed_samples = modified.clone();
        removed_samples.remove(2);
        // rebuild incoming without slot 2 by marking? sync_samples with missing slot 2 requires samples not include it; pass all except index 2
        let mut without_slot2: Vec<RenderEntitySample> = modified.clone();
        without_slot2.remove(2);
        let delta = core.sync_samples(&without_slot2);
        assert_eq!(delta.removed, vec![EntityId::new(2, 1)]);
        assert_eq!(core.active_count(), 3);
        assert!(core.slot(2).is_none());

        // Restore full set
        let delta = core.sync_samples(&modified);
        assert!(delta.added.contains(&EntityId::new(2, 1)));

        // generation reuse
        let mut gen_reuse = modified.clone();
        gen_reuse[3].id = EntityId::new(3, 2);
        let delta = core.sync_samples(&gen_reuse);
        assert!(delta.removed.contains(&EntityId::new(3, 1)));
        assert!(delta.added.contains(&EntityId::new(3, 2)));
        Ok(())
    }

    #[test]
    fn view_sync_core_interpolates_pose_and_wrapped_yaw() -> Result<(), String> {
        assert_eq!(
            interpolate_angle_rad(0.0, std::f64::consts::PI / 2.0, 0.5),
            std::f64::consts::PI / 4.0
        );
        assert_close(
            interpolate_angle_rad(0.0, std::f64::consts::PI / 2.0, 0.5),
            std::f64::consts::PI / 4.0,
            1e-12,
            "interpolated half",
        )?;
        let deg350 = 350.0_f64.to_radians();
        let deg10 = 10.0_f64.to_radians();
        let mid = interpolate_angle_rad(deg350, deg10, 0.5);
        assert!((mid - std::f64::consts::TAU).abs() < 1e-12);
        let mid2 = interpolate_angle_rad(deg10, deg350, 0.5);
        assert!(mid2.abs() < 1e-12);
        assert_eq!(interpolate_angle_rad(1.0, 2.0, 0.0), 1.0);
        assert_eq!(interpolate_angle_rad(1.0, 2.0, 1.0), 2.0);

        let previous = ViewPose {
            position: [0.0, 0.0, 0.0],
            yaw_rad: 0.0,
            turret_rel_yaw_rad: 0.0,
            turret_pitch_rad: 0.0,
        };
        let current = ViewPose {
            position: [10.0, 20.0, -30.0],
            yaw_rad: 0.0,
            turret_rel_yaw_rad: 0.0,
            turret_pitch_rad: 0.0,
        };
        let mid_pose = interpolate_pose(&previous, &current, 0.5);
        assert_eq!(mid_pose.position, [5.0, 10.0, -15.0]);

        let clamped = clamp_view_alpha(f64::NAN);
        assert_eq!(clamped, 0.0);
        let alpha_pose = interpolate_pose(&previous, &current, f64::NAN);
        assert_eq!(alpha_pose, previous);

        let slot = ViewSlotState {
            id: EntityId::new(0, 1),
            template_index: 0,
            owner: 0,
            speed_raw: 0,
            previous: previous.clone(),
            current: current.clone(),
        };
        let _ = slot.interpolated_pose(0.5);
        Ok(())
    }

    #[test]
    fn view_sync_core_time_step_updates_previous_only_on_pose_change() -> Result<(), String> {
        let mut core = ViewSyncCore::new();
        let sample = RenderEntitySample {
            id: EntityId::new(0, 1),
            template_index: 0,
            owner: 0,
            world_x: 0.0,
            world_y: 0.0,
            altitude: 0.0,
            yaw_rad: 0.0,
            turret_rel_yaw_rad: 0.0,
            turret_pitch_rad: 0.0,
            speed_raw: 1,
        };
        core.sync_samples(std::slice::from_ref(&sample));
        let first_current = core.slot(0).ok_or("missing slot 0")?.current.clone();
        let mut changed = sample.clone();
        changed.yaw_rad = 10.0_f64.to_radians();
        core.sync_samples(&[changed.clone()]);
        let slot = core.slot(0).ok_or("missing slot 0")?;
        assert_eq!(slot.previous, first_current);
        assert_eq!(slot.current.yaw_rad, changed.yaw_rad);

        core.sync_samples(&[changed.clone()]);
        let slot = core.slot(0).ok_or("missing slot 0")?;
        assert_eq!(slot.previous, first_current);

        assert_eq!(view_animation_for_speed(1), "Walk");
        assert_eq!(view_animation_for_speed(0), "Idle");
        assert_eq!(view_animation_for_speed(-1), "Idle");
        let state = core.slot(0).ok_or("missing slot 0")?;
        assert_eq!(state.animation_name(), "Walk");
        Ok(())
    }

    #[test]
    fn debug_world_steps_infantry_motion_and_preserves_holding_turret() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let base = SimWorld::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        let objects = parse_objects()?;
        let mut world = build_debug_world(&base, &objects).map_err(|error| error.to_string())?;
        let hash_before = world.hash_state();
        let ids: Vec<EntityId> = world.live_entities().collect();
        let x_before = world
            .entity_transform(ids[2])
            .ok_or("missing transform")?
            .position()
            .x
            .to_raw();
        world.step_ticks(5);
        assert_eq!(world.tick(), 5);
        let x_after = world
            .entity_transform(ids[2])
            .ok_or("missing transform")?
            .position()
            .x
            .to_raw();
        assert!(x_after > x_before);
        let y_after = world
            .entity_transform(ids[2])
            .ok_or("missing transform")?
            .position()
            .y
            .to_raw();
        assert_eq!(y_after, 900 << 16);
        let speed = world
            .entity_motion(ids[2])
            .ok_or("missing motion")?
            .current_speed()
            .to_raw();
        assert!(speed >= 65_536);
        let cell = world.partition().cell_of(ids[2]).ok_or("missing cell")?;
        let expected_cell = partition_cell_of(
            world
                .entity_transform(ids[2])
                .ok_or("missing transform")?
                .position(),
        );
        assert_eq!(cell, expected_cell);

        let turret = world.entity_turret(ids[1]).ok_or("missing turret")?;
        assert_eq!(turret.mode(), TurretMode::Holding);
        assert_eq!(turret.hold_ticks(), 55);
        assert_eq!(turret.yaw().to_raw(), 8192);
        assert_eq!(turret.pitch_raw(), 4096);

        assert_ne!(world.hash_state(), hash_before);
        let restored =
            SimWorld::from_snapshot(&world.to_snapshot()).map_err(|error| error.to_string())?;
        assert_eq!(restored.hash_state(), world.hash_state());
        Ok(())
    }

    #[test]
    fn view_sync_helpers_clamp_alpha_and_select_animation() -> Result<(), String> {
        assert_eq!(clamp_view_alpha(-1.0), 0.0);
        assert_eq!(clamp_view_alpha(0.25), 0.25);
        assert_eq!(clamp_view_alpha(2.0), 1.0);
        assert_eq!(clamp_view_alpha(f64::NAN), 0.0);
        assert_eq!(clamp_view_alpha(f64::INFINITY), 0.0);
        assert_eq!(clamp_view_alpha(f64::NEG_INFINITY), 0.0);
        assert_eq!(MAX_VIEW_SLOTS, 65_536);
        assert_eq!(DEBUG_SCENARIO_ENTITY_COUNT, 4);
        assert_eq!(
            VIEW_TEAM_COLOR_SHADER_PATH,
            "res://shaders/team_color.gdshader"
        );
        assert_eq!(
            ViewSyncError::InvalidCatalog.to_string(),
            "invalid view sync catalog"
        );

        let previous = ViewPose {
            position: [0.0, 0.0, 0.0],
            yaw_rad: 0.0,
            turret_rel_yaw_rad: 0.0,
            turret_pitch_rad: 0.0,
        };
        let current = ViewPose {
            position: [1.0, 2.0, 3.0],
            yaw_rad: 0.0,
            turret_rel_yaw_rad: 0.0,
            turret_pitch_rad: 0.0,
        };
        let interpolated = interpolate_pose(&previous, &current, 0.0);
        assert_eq!(interpolated, previous);
        let interpolated = interpolate_pose(&previous, &current, 1.0);
        assert_eq!(interpolated, current);
        Ok(())
    }

    #[test]
    fn debug_world_attaches_order_ready_brains() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let base = SimWorld::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        let objects = parse_objects()?;
        let world = build_debug_world(&base, &objects).map_err(|error| error.to_string())?;
        let ids: Vec<EntityId> = world.live_entities().collect();
        assert_eq!(ids.len(), 4);
        for id in &ids {
            assert!(world.entity_brain(*id).is_some());
        }
        for id in &ids {
            let brain = world.entity_brain(*id).ok_or("missing brain")?;
            assert_eq!(
                brain.config().vision_range,
                Fixed::from_raw(BRAIN_DEFAULT_VISION_RANGE_RAW)
            );
            assert_eq!(
                brain.config().guard_range,
                Fixed::from_raw(BRAIN_DEFAULT_GUARD_RANGE_RAW)
            );
            assert!(brain.config().auto_acquire);
            assert!(brain.config().can_move);
            assert_eq!(brain.config().weapon_slot, lc_sim::WeaponSlotIndex::Primary);
            assert!(brain.acquired_target().is_none());
        }
        let brain0 = world.entity_brain(ids[0]).ok_or("missing brain 0")?;
        assert_eq!(brain0.order(), lc_sim::BrainOrder::Idle);
        let brain1 = world.entity_brain(ids[1]).ok_or("missing brain 1")?;
        assert_eq!(brain1.order(), lc_sim::BrainOrder::Idle);
        let brain2 = world.entity_brain(ids[2]).ok_or("missing brain 2")?;
        assert_eq!(
            brain2.order(),
            lc_sim::BrainOrder::MoveTo(FixedVec2::new(Fixed::from_int(950), Fixed::from_int(900)))
        );
        if let lc_sim::BrainOrder::MoveTo(point) = brain2.order() {
            assert_eq!(point.x.to_raw(), 950 << 16);
            assert_eq!(point.y.to_raw(), 900 << 16);
        }
        let brain3 = world.entity_brain(ids[3]).ok_or("missing brain 3")?;
        assert_eq!(brain3.order(), lc_sim::BrainOrder::Idle);
        Ok(())
    }
}
