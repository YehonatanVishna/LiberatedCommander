// SPDX-License-Identifier: GPL-3.0-or-later
//! Orbit camera rig core and Godot `CameraRig` node driven by `gamedata.data`.

use std::fmt;

use godot::classes::{Camera3D, INode3D, Node3D};
use godot::obj::WithBaseField;
use godot::prelude::*;
use lc_data::{CameraDef, MapData};

use crate::data_catalog::DataCatalog;

pub const CAMERA_DEGREES_PER_TURN: f64 = 360.0;
pub const MAX_CAMERA_COORD_ABS: f64 = 1_000_000.0;

const MAP_WORLD_XY_FACTOR: f64 = 10.0;
const MAP_HEIGHT_SCALE: f64 = 0.625;
const MAX_MAP_GRID_DIMENSION: u32 = 512;
const MAX_DECIMAL_INTEGER_DIGITS: usize = 12;
const MAX_DECIMAL_FRACTION_DIGITS: usize = 12;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CameraRigError {
    InvalidDecimal,
    InvalidSettings,
    InvalidMap,
    NonFiniteInput,
    OutOfRangeInput,
    MissingDatabase,
    MissingMap,
}

impl fmt::Display for CameraRigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidDecimal => "invalid camera decimal",
            Self::InvalidSettings => "invalid camera settings",
            Self::InvalidMap => "invalid map data for camera",
            Self::NonFiniteInput => "non-finite camera input",
            Self::OutOfRangeInput => "camera coordinate out of range",
            Self::MissingDatabase => "data catalog has no loaded database",
            Self::MissingMap => "map not found",
        };
        f.write_str(message)
    }
}

impl std::error::Error for CameraRigError {}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraSettings {
    pub edge_scroll_px: i64,
    pub fov_deg: f64,
    pub initial_height: f64,
    pub max_height: f64,
    pub min_height: f64,
    pub pitch_deg: f64,
    pub pitch_max_deg: f64,
    pub pitch_min_deg: f64,
    pub wheel_zoom_step: f64,
    pub yaw_deg: f64,
}

impl CameraSettings {
    pub fn port_defaults() -> Self {
        Self {
            edge_scroll_px: 3,
            fov_deg: 50.0,
            initial_height: 380.0,
            max_height: 380.0,
            min_height: 120.0,
            pitch_deg: 37.5,
            pitch_max_deg: 89.9,
            pitch_min_deg: 0.1,
            wheel_zoom_step: 10.0,
            yaw_deg: 0.0,
        }
    }

    pub fn from_camera_def(def: &CameraDef) -> Result<Self, CameraRigError> {
        let settings = Self {
            edge_scroll_px: def.edge_scroll_px,
            fov_deg: parse_plain_decimal_f64(&def.fov_deg)?,
            initial_height: parse_plain_decimal_f64(&def.initial_height)?,
            max_height: parse_plain_decimal_f64(&def.max_height)?,
            min_height: parse_plain_decimal_f64(&def.min_height)?,
            pitch_deg: parse_plain_decimal_f64(&def.pitch_deg)?,
            pitch_max_deg: parse_plain_decimal_f64(&def.pitch_max_deg)?,
            pitch_min_deg: parse_plain_decimal_f64(&def.pitch_min_deg)?,
            wheel_zoom_step: parse_plain_decimal_f64(&def.wheel_zoom_step)?,
            yaw_deg: parse_plain_decimal_f64(&def.yaw_deg)?,
        };
        settings.validate()?;
        Ok(settings)
    }

    pub fn validate(&self) -> Result<(), CameraRigError> {
        let all_finite = self.fov_deg.is_finite()
            && self.initial_height.is_finite()
            && self.max_height.is_finite()
            && self.min_height.is_finite()
            && self.pitch_deg.is_finite()
            && self.pitch_max_deg.is_finite()
            && self.pitch_min_deg.is_finite()
            && self.wheel_zoom_step.is_finite()
            && self.yaw_deg.is_finite();
        if !all_finite
            || self.fov_deg <= 0.0
            || self.fov_deg >= 180.0
            || self.min_height <= 0.0
            || self.max_height < self.min_height
            || self.max_height > MAX_CAMERA_COORD_ABS
            || self.initial_height < self.min_height
            || self.initial_height > self.max_height
            || self.pitch_min_deg < 0.001
            || self.pitch_max_deg > 89.999
            || self.pitch_max_deg < self.pitch_min_deg
            || self.pitch_deg < self.pitch_min_deg
            || self.pitch_deg > self.pitch_max_deg
            || self.wheel_zoom_step <= 0.0
            || self.edge_scroll_px < 0
        {
            return Err(CameraRigError::InvalidSettings);
        }
        Ok(())
    }
}

pub fn parse_plain_decimal_f64(raw: &str) -> Result<f64, CameraRigError> {
    if raw.is_empty() || !raw.is_ascii() {
        return Err(CameraRigError::InvalidDecimal);
    }
    let (negative, body) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    let (integer_part, fraction_part) = match body.split_once('.') {
        Some((integer_part, fraction_part)) => (integer_part, Some(fraction_part)),
        None => (body, None),
    };
    let integer_bytes = integer_part.as_bytes();
    if integer_bytes.is_empty()
        || integer_bytes.len() > MAX_DECIMAL_INTEGER_DIGITS
        || !integer_bytes.iter().all(|b| b.is_ascii_digit())
        || (integer_bytes.len() > 1 && integer_bytes.first() == Some(&b'0'))
    {
        return Err(CameraRigError::InvalidDecimal);
    }
    if let Some(fraction) = fraction_part {
        let fraction_bytes = fraction.as_bytes();
        if fraction_bytes.is_empty()
            || fraction_bytes.len() > MAX_DECIMAL_FRACTION_DIGITS
            || !fraction_bytes.iter().all(|b| b.is_ascii_digit())
        {
            return Err(CameraRigError::InvalidDecimal);
        }
    }
    if negative {
        let integer_is_zero = integer_bytes.iter().all(|b| *b == b'0');
        let fraction_is_zero = match fraction_part {
            Some(fraction) => fraction.bytes().all(|b| b == b'0'),
            None => true,
        };
        if integer_is_zero && fraction_is_zero {
            return Err(CameraRigError::InvalidDecimal);
        }
    }
    let value = raw
        .parse::<f64>()
        .map_err(|_| CameraRigError::InvalidDecimal)?;
    if !value.is_finite() {
        return Err(CameraRigError::InvalidDecimal);
    }
    Ok(value)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraMapData {
    pub width: u32,
    pub height: u32,
    pub border: u32,
    pub playable_width: u32,
    pub playable_height: u32,
    pub heights: Vec<u8>,
    pub initial_x: f64,
    pub initial_y: f64,
}

impl CameraMapData {
    pub fn from_map(map: &MapData) -> Result<Self, CameraRigError> {
        let to_u32 = |value: i64| u32::try_from(value).map_err(|_| CameraRigError::InvalidMap);
        let width = to_u32(map.width)?;
        let height = to_u32(map.height)?;
        let border = to_u32(map.border)?;
        let playable_width = to_u32(map.playable_width)?;
        let playable_height = to_u32(map.playable_height)?;
        if width == 0
            || height == 0
            || width > MAX_MAP_GRID_DIMENSION
            || height > MAX_MAP_GRID_DIMENSION
            || playable_width == 0
            || playable_height == 0
        {
            return Err(CameraRigError::InvalidMap);
        }
        if map.height_scale != "0.625" || map.world_xy_factor != "10" {
            return Err(CameraRigError::InvalidMap);
        }
        let double_border = border.checked_mul(2).ok_or(CameraRigError::InvalidMap)?;
        let expected_width = playable_width
            .checked_add(double_border)
            .ok_or(CameraRigError::InvalidMap)?;
        let expected_height = playable_height
            .checked_add(double_border)
            .ok_or(CameraRigError::InvalidMap)?;
        if expected_width != width || expected_height != height {
            return Err(CameraRigError::InvalidMap);
        }
        let expected_heights_u32 = width
            .checked_mul(height)
            .ok_or(CameraRigError::InvalidMap)?;
        let expected_heights =
            usize::try_from(expected_heights_u32).map_err(|_| CameraRigError::InvalidMap)?;
        if map.heights.len() != expected_heights {
            return Err(CameraRigError::InvalidMap);
        }
        let initial_x = parse_plain_decimal_f64(&map.initial_camera.x)?;
        let initial_y = parse_plain_decimal_f64(&map.initial_camera.y)?;
        let _initial_z = parse_plain_decimal_f64(&map.initial_camera.z)?;
        if initial_x.abs() > MAX_CAMERA_COORD_ABS || initial_y.abs() > MAX_CAMERA_COORD_ABS {
            return Err(CameraRigError::InvalidMap);
        }
        Ok(Self {
            width,
            height,
            border,
            playable_width,
            playable_height,
            heights: map.heights.clone(),
            initial_x,
            initial_y,
        })
    }

    pub fn bounds_width_world(&self) -> f64 {
        f64::from(self.playable_width) * MAP_WORLD_XY_FACTOR
    }

    pub fn bounds_height_world(&self) -> f64 {
        f64::from(self.playable_height) * MAP_WORLD_XY_FACTOR
    }

    pub fn clamp_pivot(&self, x: f64, y: f64) -> (f64, f64) {
        (
            x.clamp(0.0, self.bounds_width_world()),
            y.clamp(0.0, self.bounds_height_world()),
        )
    }

    pub fn height_at_world(&self, x: f64, y: f64) -> f64 {
        if self.width == 0 || self.height == 0 {
            return 0.0;
        }
        let width = self.width as usize;
        let height = self.height as usize;
        let u = x / MAP_WORLD_XY_FACTOR + f64::from(self.border);
        let v = y / MAP_WORLD_XY_FACTOR + f64::from(self.border);
        let u = u.clamp(0.0, f64::from(self.width - 1));
        let v = v.clamp(0.0, f64::from(self.height - 1));
        let x0 = u.floor() as usize;
        let y0 = v.floor() as usize;
        let x1 = (x0 + 1).min(width - 1);
        let y1 = (y0 + 1).min(height - 1);
        let fx = u - x0 as f64;
        let fy = v - y0 as f64;
        let sample = |index: usize| self.heights.get(index).copied().map_or(0.0, f64::from);
        let h00 = sample(y0 * width + x0);
        let h10 = sample(y0 * width + x1);
        let h01 = sample(y1 * width + x0);
        let h11 = sample(y1 * width + x1);
        let top = h00 + (h10 - h00) * fx;
        let bottom = h01 + (h11 - h01) * fx;
        (top + (bottom - top) * fy) * MAP_HEIGHT_SCALE
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CameraPose {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub fov_deg: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraState {
    pub settings: CameraSettings,
    pub pivot_x: f64,
    pub pivot_y: f64,
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub height: f64,
    pub map: Option<CameraMapData>,
    pub ground_z: f64,
}

impl Default for CameraState {
    fn default() -> Self {
        let settings = CameraSettings::port_defaults();
        let yaw_deg = normalize_degrees(settings.yaw_deg);
        let pitch_deg = settings.pitch_deg;
        let height = settings.initial_height;
        Self {
            settings,
            pivot_x: 0.0,
            pivot_y: 0.0,
            yaw_deg,
            pitch_deg,
            height,
            map: None,
            ground_z: 0.0,
        }
    }
}

impl CameraState {
    pub fn new(settings: CameraSettings) -> Result<Self, CameraRigError> {
        settings.validate()?;
        let yaw_deg = normalize_degrees(settings.yaw_deg);
        let pitch_deg = settings.pitch_deg;
        let height = settings.initial_height;
        Ok(Self {
            settings,
            pivot_x: 0.0,
            pivot_y: 0.0,
            yaw_deg,
            pitch_deg,
            height,
            map: None,
            ground_z: 0.0,
        })
    }

    pub fn reset_orientation_and_zoom(&mut self) {
        self.yaw_deg = normalize_degrees(self.settings.yaw_deg);
        self.pitch_deg = self
            .settings
            .pitch_deg
            .clamp(self.settings.pitch_min_deg, self.settings.pitch_max_deg);
        self.height = self
            .settings
            .initial_height
            .clamp(self.settings.min_height, self.settings.max_height);
    }

    pub fn set_map(&mut self, map: CameraMapData) {
        let (pivot_x, pivot_y) = map.clamp_pivot(map.initial_x, map.initial_y);
        let ground_z = map.height_at_world(pivot_x, pivot_y);
        self.map = Some(map);
        self.pivot_x = pivot_x;
        self.pivot_y = pivot_y;
        self.ground_z = ground_z;
    }

    pub fn set_pivot(&mut self, x: f64, y: f64) -> Result<(), CameraRigError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        if x.abs() > MAX_CAMERA_COORD_ABS || y.abs() > MAX_CAMERA_COORD_ABS {
            return Err(CameraRigError::OutOfRangeInput);
        }
        if let Some(map) = &self.map {
            let (clamped_x, clamped_y) = map.clamp_pivot(x, y);
            let ground_z = map.height_at_world(clamped_x, clamped_y);
            self.pivot_x = clamped_x;
            self.pivot_y = clamped_y;
            self.ground_z = ground_z;
        } else {
            self.pivot_x = x;
            self.pivot_y = y;
            self.ground_z = 0.0;
        }
        Ok(())
    }

    pub fn pan(&mut self, dx: f64, dy: f64) -> Result<(), CameraRigError> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        let next_x = self.pivot_x + dx;
        let next_y = self.pivot_y + dy;
        if !next_x.is_finite() || !next_y.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        self.set_pivot(next_x, next_y)
    }

    pub fn zoom_by_notches(&mut self, notches: i32) {
        let target = self.height - self.settings.wheel_zoom_step * f64::from(notches);
        self.height = target.clamp(self.settings.min_height, self.settings.max_height);
    }

    pub fn rotate_yaw(&mut self, delta_deg: f64) -> Result<(), CameraRigError> {
        if !delta_deg.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        let sum = self.yaw_deg + delta_deg;
        if !sum.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        self.yaw_deg = normalize_degrees(sum);
        Ok(())
    }

    pub fn rotate_pitch(&mut self, delta_deg: f64) -> Result<(), CameraRigError> {
        if !delta_deg.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        let sum = self.pitch_deg + delta_deg;
        if !sum.is_finite() {
            return Err(CameraRigError::NonFiniteInput);
        }
        self.pitch_deg = sum.clamp(self.settings.pitch_min_deg, self.settings.pitch_max_deg);
        Ok(())
    }

    pub fn pose(&self) -> CameraPose {
        let yaw_rad = self.yaw_deg.to_radians();
        let pitch_rad = self.pitch_deg.to_radians();
        let forward_x = yaw_rad.sin();
        let forward_y = yaw_rad.cos();
        let horizontal = self.height / pitch_rad.tan();
        let cam_x = self.pivot_x - forward_x * horizontal;
        let cam_y = self.pivot_y - forward_y * horizontal;
        let cam_z = self.ground_z + self.height;
        CameraPose {
            eye: [cam_x, cam_z, -cam_y],
            target: [self.pivot_x, self.ground_z, -self.pivot_y],
            fov_deg: self.settings.fov_deg,
        }
    }
}

fn normalize_degrees(deg: f64) -> f64 {
    let rem = deg % CAMERA_DEGREES_PER_TURN;
    let out = if rem < 0.0 {
        rem + CAMERA_DEGREES_PER_TURN
    } else {
        rem
    };
    if out >= CAMERA_DEGREES_PER_TURN || out == 0.0 {
        0.0
    } else {
        out
    }
}

#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct CameraRig {
    state: CameraState,
    camera: Option<Gd<Camera3D>>,
    last_error: String,
    base: Base<Node3D>,
}

#[godot_api]
impl INode3D for CameraRig {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            state: CameraState::default(),
            camera: None,
            last_error: String::new(),
            base,
        }
    }

    fn ready(&mut self) {
        let mut camera = match self.base().try_get_node_as::<Camera3D>("Camera3D") {
            Some(existing) => existing,
            None => {
                let mut created = Camera3D::new_alloc();
                created.set_name("Camera3D");
                self.base_mut().add_child(&created);
                created
            }
        };
        camera.set_current(true);
        self.camera = Some(camera);
        self.apply_pose();
    }
}

#[godot_api]
impl CameraRig {
    #[func]
    pub fn configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool {
        let result = {
            let catalog_ref = catalog.bind();
            match catalog_ref.database() {
                None => Err(CameraRigError::MissingDatabase),
                Some(db) => {
                    CameraSettings::from_camera_def(&db.gamedata.camera).and_then(CameraState::new)
                }
            }
        };
        match result {
            Ok(state) => {
                self.state = state;
                self.last_error.clear();
                self.apply_pose();
                true
            }
            Err(error) => self.record_error(error),
        }
    }

    #[func]
    pub fn set_map_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool {
        let map_id = map_id.to_string();
        let result = {
            let catalog_ref = catalog.bind();
            match catalog_ref.database() {
                None => Err(CameraRigError::MissingDatabase),
                Some(db) => match db.map(map_id.as_str()) {
                    None => Err(CameraRigError::MissingMap),
                    Some(map) => CameraMapData::from_map(map),
                },
            }
        };
        match result {
            Ok(map_data) => {
                self.state.set_map(map_data);
                self.last_error.clear();
                self.apply_pose();
                true
            }
            Err(error) => self.record_error(error),
        }
    }

    #[func]
    pub fn reset_camera(&mut self) -> bool {
        self.state.reset_orientation_and_zoom();
        self.last_error.clear();
        self.apply_pose();
        true
    }

    #[func]
    pub fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        match self.state.set_pivot(x, y) {
            Ok(()) => {
                self.last_error.clear();
                self.apply_pose();
                true
            }
            Err(error) => self.record_error(error),
        }
    }

    #[func]
    pub fn pan(&mut self, dx: f64, dy: f64) -> bool {
        match self.state.pan(dx, dy) {
            Ok(()) => {
                self.last_error.clear();
                self.apply_pose();
                true
            }
            Err(error) => self.record_error(error),
        }
    }

    #[func]
    pub fn zoom_by_notches(&mut self, notches: i32) -> bool {
        self.state.zoom_by_notches(notches);
        self.last_error.clear();
        self.apply_pose();
        true
    }

    #[func]
    pub fn rotate_yaw(&mut self, delta_deg: f64) -> bool {
        match self.state.rotate_yaw(delta_deg) {
            Ok(()) => {
                self.last_error.clear();
                self.apply_pose();
                true
            }
            Err(error) => self.record_error(error),
        }
    }

    #[func]
    pub fn rotate_pitch(&mut self, delta_deg: f64) -> bool {
        match self.state.rotate_pitch(delta_deg) {
            Ok(()) => {
                self.last_error.clear();
                self.apply_pose();
                true
            }
            Err(error) => self.record_error(error),
        }
    }

    #[func]
    pub fn get_pivot_x(&self) -> f64 {
        self.state.pivot_x
    }

    #[func]
    pub fn get_pivot_y(&self) -> f64 {
        self.state.pivot_y
    }

    #[func]
    pub fn get_yaw_deg(&self) -> f64 {
        self.state.yaw_deg
    }

    #[func]
    pub fn get_pitch_deg(&self) -> f64 {
        self.state.pitch_deg
    }

    #[func]
    pub fn get_height(&self) -> f64 {
        self.state.height
    }

    #[func]
    pub fn get_ground_z(&self) -> f64 {
        self.state.ground_z
    }

    #[func]
    pub fn get_fov_deg(&self) -> f64 {
        self.state.settings.fov_deg
    }

    #[func]
    pub fn get_min_height(&self) -> f64 {
        self.state.settings.min_height
    }

    #[func]
    pub fn get_max_height(&self) -> f64 {
        self.state.settings.max_height
    }

    #[func]
    pub fn get_pitch_min_deg(&self) -> f64 {
        self.state.settings.pitch_min_deg
    }

    #[func]
    pub fn get_pitch_max_deg(&self) -> f64 {
        self.state.settings.pitch_max_deg
    }

    #[func]
    pub fn get_wheel_zoom_step(&self) -> f64 {
        self.state.settings.wheel_zoom_step
    }

    #[func]
    pub fn get_edge_scroll_px(&self) -> i64 {
        self.state.settings.edge_scroll_px
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    #[func]
    pub fn has_map(&self) -> bool {
        self.state.map.is_some()
    }

    fn record_error(&mut self, error: CameraRigError) -> bool {
        self.last_error = error.to_string();
        false
    }

    fn apply_pose(&mut self) {
        if self
            .camera
            .as_ref()
            .is_some_and(|camera| !camera.is_instance_valid())
        {
            self.camera = None;
            return;
        }
        let pose = self.state.pose();
        let Some(camera) = self.camera.as_mut() else {
            return;
        };
        let eye = Vector3::new(pose.eye[0] as f32, pose.eye[1] as f32, pose.eye[2] as f32);
        let target = Vector3::new(
            pose.target[0] as f32,
            pose.target[1] as f32,
            pose.target[2] as f32,
        );
        let forward = (target - eye).normalized();
        let right = forward.cross(Vector3::new(0.0, 1.0, 0.0)).normalized();
        let up = right.cross(forward);
        let basis = Basis::from_cols(right, up, -forward);
        camera.set_transform(Transform3D::new(basis, eye));
        camera.set_fov(pose.fov_deg as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAMEDATA_JSON: &str = include_str!("../../lc-data/tests/fixtures/data/gamedata.data");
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

    fn parse_gamedata() -> Result<lc_data::GameDataTable, String> {
        serde_json::from_str(GAMEDATA_JSON).map_err(|error| error.to_string())
    }

    fn parse_dustbowl() -> Result<MapData, String> {
        serde_json::from_slice(DUSTBOWL_BYTES).map_err(|error| error.to_string())
    }

    #[test]
    fn camera_settings_port_defaults_match_gamedata_fixture() -> Result<(), String> {
        let gd = parse_gamedata()?;
        let settings =
            CameraSettings::from_camera_def(&gd.camera).map_err(|error| error.to_string())?;
        let defaults = CameraSettings::port_defaults();
        assert_eq!(settings, defaults);
        assert_eq!(defaults.edge_scroll_px, 3);
        assert_eq!(defaults.fov_deg, 50.0);
        assert_eq!(defaults.initial_height, 380.0);
        assert_eq!(defaults.max_height, 380.0);
        assert_eq!(defaults.min_height, 120.0);
        assert_eq!(defaults.pitch_deg, 37.5);
        assert_eq!(defaults.pitch_max_deg, 89.9);
        assert_eq!(defaults.pitch_min_deg, 0.1);
        assert_eq!(defaults.wheel_zoom_step, 10.0);
        assert_eq!(defaults.yaw_deg, 0.0);
        assert!(defaults.validate().is_ok());
        Ok(())
    }

    #[test]
    fn camera_settings_decimal_parser_grammar_and_validation() -> Result<(), String> {
        let accepted = [
            ("0", 0.0),
            ("10", 10.0),
            ("37.5", 37.5),
            ("0.1", 0.1),
            ("89.9", 89.9),
            ("-12.25", -12.25),
        ];
        for (raw, expected) in accepted {
            let value = parse_plain_decimal_f64(raw).map_err(|error| format!("{raw}: {error}"))?;
            assert_close(value, expected, 1e-12, raw)?;
        }
        let large = parse_plain_decimal_f64("100000000000.123456789012")
            .map_err(|error| format!("large decimal rejected: {error}"))?;
        assert!(large.is_finite());
        assert!(large > 100_000_000_000.0);

        let rejected = [
            "",
            " ",
            "+1",
            "-0",
            "-0.0",
            "01",
            "00",
            ".5",
            "1.",
            "1e2",
            "NaN",
            "inf",
            "1_0",
            " 1",
            "1 ",
            "1.1234567890123",
            "1234567890123",
            "1..2",
            "1,5",
        ];
        for raw in rejected {
            assert_eq!(
                parse_plain_decimal_f64(raw),
                Err(CameraRigError::InvalidDecimal),
                "{raw:?}"
            );
        }

        let defaults = CameraSettings::port_defaults();
        assert_eq!(defaults.validate(), Ok(()));

        let mut settings = defaults.clone();
        settings.fov_deg = 0.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.fov_deg = 180.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.fov_deg = f64::NAN;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.min_height = 0.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.max_height = 119.999;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.max_height = 1_000_001.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.min_height = 1_000_001.0;
        settings.max_height = 1_000_001.0;
        settings.initial_height = 1_000_001.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.initial_height = 119.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.initial_height = 381.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_min_deg = 0.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_min_deg = 0.0009;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_max_deg = 90.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_max_deg = 89.9991;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_max_deg = 0.05;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_deg = 0.05;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.pitch_deg = 89.95;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.wheel_zoom_step = 0.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.wheel_zoom_step = -1.0;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.edge_scroll_px = -1;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));
        let mut settings = defaults.clone();
        settings.yaw_deg = f64::INFINITY;
        assert_eq!(settings.validate(), Err(CameraRigError::InvalidSettings));

        let boundary = CameraSettings {
            min_height: 120.0,
            max_height: 120.0,
            initial_height: 120.0,
            fov_deg: 179.9,
            pitch_min_deg: 0.001,
            pitch_max_deg: 89.999,
            pitch_deg: 45.0,
            ..CameraSettings::port_defaults()
        };
        assert_eq!(boundary.validate(), Ok(()));
        Ok(())
    }

    #[test]
    fn camera_settings_from_camera_def_rejects_bad_decimal() -> Result<(), String> {
        let gd = parse_gamedata()?;
        let base_camera = gd.camera;
        let mut camera = base_camera.clone();
        camera.fov_deg = "1e2".to_string();
        assert_eq!(
            CameraSettings::from_camera_def(&camera),
            Err(CameraRigError::InvalidDecimal)
        );
        let mut camera = base_camera.clone();
        camera.min_height = "0".to_string();
        assert_eq!(
            CameraSettings::from_camera_def(&camera),
            Err(CameraRigError::InvalidSettings)
        );
        let mut camera = base_camera.clone();
        camera.pitch_min_deg = "-0".to_string();
        assert_eq!(
            CameraSettings::from_camera_def(&camera),
            Err(CameraRigError::InvalidDecimal)
        );
        let mut camera = base_camera.clone();
        camera.edge_scroll_px = -1;
        assert_eq!(
            CameraSettings::from_camera_def(&camera),
            Err(CameraRigError::InvalidSettings)
        );
        CameraSettings::from_camera_def(&base_camera).map_err(|error| error.to_string())?;
        Ok(())
    }

    #[test]
    fn camera_map_from_map_validates_and_samples_heights_exactly() -> Result<(), String> {
        let map = parse_dustbowl()?;
        let camera_map = CameraMapData::from_map(&map).map_err(|error| error.to_string())?;
        assert_eq!(camera_map.width, 180);
        assert_eq!(camera_map.height, 180);
        assert_eq!(camera_map.border, 10);
        assert_eq!(camera_map.playable_width, 160);
        assert_eq!(camera_map.playable_height, 160);
        assert_eq!(camera_map.heights.len(), 32_400);
        assert_eq!(camera_map.initial_x, 800.0);
        assert_eq!(camera_map.initial_y, 800.0);
        assert_eq!(camera_map.bounds_width_world(), 1600.0);
        assert_eq!(camera_map.bounds_height_world(), 1600.0);

        let samples = [
            (0.0, 0.0, 52.5),
            (5.0, 5.0, 52.03125),
            (800.0, 800.0, 30.0),
            (1600.0, 1600.0, 51.25),
            (1600.0, 0.0, 55.0),
            (-500.0, -500.0, 69.375),
            (5000.0, 5000.0, 67.5),
            (0.0, 1600.0, 52.5),
            (50.0, 1525.0, 44.0625),
            (850.0, 725.0, 30.0),
        ];
        for (x, y, expected) in samples {
            let actual = camera_map.height_at_world(x, y);
            assert_close(actual, expected, 1e-9, &format!("height({x},{y})"))?;
        }

        let h_a = camera_map.height_at_world(0.0, 0.0);
        let h_b = camera_map.height_at_world(800.0, 800.0);
        let h_c = camera_map.height_at_world(1600.0, 1600.0);
        assert!(h_a != h_b && h_a != h_c && h_b != h_c);
        Ok(())
    }

    #[test]
    fn camera_map_from_map_rejects_malformed_map_data() -> Result<(), String> {
        let map = parse_dustbowl()?;
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.heights.pop();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.width = 0;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.height = 0;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.border = -1;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.playable_width = 0;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.playable_height = 0;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.playable_height = 1;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.border = 9;
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.height_scale = "0.5".to_string();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.world_xy_factor = "20".to_string();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.width = 513;
        broken.height = 513;
        broken.border = 10;
        broken.playable_width = 493;
        broken.playable_height = 493;
        broken.heights = vec![0_u8; 513 * 513];
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut boundary = map.clone();
        boundary.border = 0;
        boundary.width = 512;
        boundary.height = 512;
        boundary.playable_width = 512;
        boundary.playable_height = 512;
        boundary.heights = vec![0_u8; 512 * 512];
        assert!(CameraMapData::from_map(&boundary).is_ok());

        let mut broken = map.clone();
        broken.initial_camera.x = "1e2".to_string();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidDecimal)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.initial_camera.x = "1000001".to_string();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.initial_camera.y = "-1000001".to_string();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidMap)
        );
        assert!(CameraMapData::from_map(&map).is_ok());

        let mut broken = map.clone();
        broken.initial_camera.z = "1e2".to_string();
        assert_eq!(
            CameraMapData::from_map(&broken),
            Err(CameraRigError::InvalidDecimal)
        );
        assert!(CameraMapData::from_map(&map).is_ok());
        Ok(())
    }

    #[test]
    fn camera_state_zoom_rotate_reset_and_ground_clamping() -> Result<(), String> {
        let settings = CameraSettings::port_defaults();
        let mut state = CameraState::new(settings.clone()).map_err(|error| error.to_string())?;
        assert_eq!(state.settings, settings);
        assert_eq!(state.pivot_x, 0.0);
        assert_eq!(state.pivot_y, 0.0);
        assert_eq!(state.yaw_deg, 0.0);
        assert_eq!(state.pitch_deg, 37.5);
        assert_eq!(state.height, 380.0);
        assert_eq!(state.ground_z, 0.0);
        assert!(state.map.is_none());

        state.zoom_by_notches(1);
        assert_eq!(state.height, 370.0);
        state.zoom_by_notches(100);
        assert_eq!(state.height, 120.0);
        state.zoom_by_notches(-100);
        assert_eq!(state.height, 380.0);
        state.zoom_by_notches(i32::MAX);
        assert_eq!(state.height, 120.0);
        state.zoom_by_notches(i32::MIN);
        assert_eq!(state.height, 380.0);

        state.rotate_yaw(90.0).map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 90.0);
        state
            .rotate_yaw(-450.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 0.0);
        state.rotate_yaw(-1.0).map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 359.0);
        state.rotate_yaw(720.0).map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 359.0);
        state.rotate_yaw(1.0).map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 0.0);
        state.rotate_yaw(-0.0).map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 0.0);
        state
            .rotate_yaw(-1.0e-20)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.yaw_deg, 0.0);

        state
            .rotate_pitch(1000.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pitch_deg, 89.9);
        state
            .rotate_pitch(-1000.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pitch_deg, 0.1);
        state
            .rotate_pitch(37.4)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pitch_deg, 37.5);

        state
            .set_pivot(12.0, 34.0)
            .map_err(|error| error.to_string())?;
        state.rotate_yaw(15.0).map_err(|error| error.to_string())?;
        state.rotate_pitch(5.0).map_err(|error| error.to_string())?;
        state.zoom_by_notches(3);
        state.reset_orientation_and_zoom();
        assert_eq!(state.yaw_deg, 0.0);
        assert_eq!(state.pitch_deg, 37.5);
        assert_eq!(state.height, 380.0);
        assert_eq!(state.pivot_x, 12.0);
        assert_eq!(state.pivot_y, 34.0);
        assert_eq!(state.ground_z, 0.0);
        Ok(())
    }

    #[test]
    fn camera_state_rejects_non_finite_inputs_without_mutation() {
        let mut state = CameraState::default();
        let before = state.clone();
        assert_eq!(
            state.set_pivot(f64::NAN, 0.0),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.set_pivot(0.0, f64::INFINITY),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.pan(0.0, f64::NAN),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.pan(f64::MAX, f64::MAX),
            Err(CameraRigError::OutOfRangeInput)
        );
        assert_eq!(state, before);
        let mut overflow_state = CameraState {
            pivot_x: f64::MAX,
            pivot_y: f64::MAX,
            ..CameraState::default()
        };
        let overflow_before = overflow_state.clone();
        assert_eq!(
            overflow_state.pan(f64::MAX, f64::MAX),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(overflow_state, overflow_before);
        assert_eq!(
            state.set_pivot(1_000_001.0, 0.0),
            Err(CameraRigError::OutOfRangeInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.set_pivot(0.0, -1_000_001.0),
            Err(CameraRigError::OutOfRangeInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.rotate_yaw(f64::NAN),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.rotate_yaw(f64::NEG_INFINITY),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.rotate_pitch(f64::NAN),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);
        assert_eq!(
            state.rotate_pitch(f64::INFINITY),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);

        assert_eq!(state.set_pivot(1.5, -2.5), Ok(()));
        assert_eq!(state.pivot_x, 1.5);
        assert_eq!(state.pivot_y, -2.5);
        assert_eq!(state.set_pivot(1_000_000.0, -1_000_000.0), Ok(()));
        assert_eq!(state.pivot_x, 1_000_000.0);
        assert_eq!(state.pivot_y, -1_000_000.0);
        assert_eq!(state.set_pivot(0.0, 0.0), Ok(()));
        assert_eq!(state.pan(0.5, 0.5), Ok(()));
        assert_eq!(state.pivot_x, 0.5);
        assert_eq!(state.pivot_y, 0.5);
        assert_eq!(state.rotate_yaw(10.0), Ok(()));
        assert_eq!(state.yaw_deg, 10.0);
        assert_eq!(state.rotate_pitch(1.0), Ok(()));
        assert_eq!(state.pitch_deg, 38.5);
    }

    #[test]
    fn camera_state_pose_default_and_axis_aligned_exact() -> Result<(), String> {
        let pose = CameraState::default().pose();
        assert_close(pose.eye[0], 0.0, 1e-6, "default eye x")?;
        assert_close(pose.eye[1], 380.0, 1e-6, "default eye y")?;
        assert_close(pose.eye[2], 495.22564167965817, 1e-6, "default eye z")?;
        assert_close(pose.target[0], 0.0, 1e-6, "default target x")?;
        assert_close(pose.target[1], 0.0, 1e-6, "default target y")?;
        assert_close(pose.target[2], 0.0, 1e-6, "default target z")?;
        assert_eq!(pose.fov_deg, 50.0);

        let mut s = CameraState::default();
        s.rotate_pitch(7.5).map_err(|error| error.to_string())?;
        assert_eq!(s.pitch_deg, 45.0);
        let pose = s.pose();
        assert_close(pose.eye[0], 0.0, 1e-6, "pitch45 eye x")?;
        assert_close(pose.eye[1], 380.0, 1e-6, "pitch45 eye y")?;
        assert_close(pose.eye[2], 380.0, 1e-6, "pitch45 eye z")?;
        assert_close(pose.target[0], 0.0, 1e-6, "pitch45 target x")?;
        assert_close(pose.target[1], 0.0, 1e-6, "pitch45 target y")?;
        assert_close(pose.target[2], 0.0, 1e-6, "pitch45 target z")?;

        s.rotate_yaw(90.0).map_err(|error| error.to_string())?;
        let pose = s.pose();
        assert_close(pose.eye[0], -380.0, 1e-6, "yaw90 eye x")?;
        assert_close(pose.eye[1], 380.0, 1e-6, "yaw90 eye y")?;
        assert_close(pose.eye[2], 0.0, 1e-6, "yaw90 eye z")?;
        assert_close(pose.target[0], 0.0, 1e-6, "yaw90 target x")?;
        assert_close(pose.target[1], 0.0, 1e-6, "yaw90 target y")?;
        assert_close(pose.target[2], 0.0, 1e-6, "yaw90 target z")?;

        let dustbowl = parse_dustbowl()?;
        let map = CameraMapData::from_map(&dustbowl).map_err(|error| error.to_string())?;
        let mut s =
            CameraState::new(CameraSettings::port_defaults()).map_err(|error| error.to_string())?;
        s.set_map(map);
        let pose = s.pose();
        assert_close(pose.eye[0], 800.0, 1e-6, "map eye x")?;
        assert_close(pose.eye[1], 410.0, 1e-6, "map eye y")?;
        assert_close(pose.eye[2], -304.77435832034183, 1e-6, "map eye z")?;
        assert_close(pose.target[0], 800.0, 1e-6, "map target x")?;
        assert_close(pose.target[1], 30.0, 1e-6, "map target y")?;
        assert_close(pose.target[2], -800.0, 1e-6, "map target z")?;

        s.rotate_yaw(90.0).map_err(|error| error.to_string())?;
        let pose = s.pose();
        assert_close(pose.eye[0], 304.77435832034183, 1e-6, "map yaw90 eye x")?;
        assert_close(pose.eye[1], 410.0, 1e-6, "map yaw90 eye y")?;
        assert_close(pose.eye[2], -800.0, 1e-6, "map yaw90 eye z")?;
        assert_close(pose.target[0], 800.0, 1e-6, "map yaw90 target x")?;
        assert_close(pose.target[1], 30.0, 1e-6, "map yaw90 target y")?;
        assert_close(pose.target[2], -800.0, 1e-6, "map yaw90 target z")?;

        s.rotate_yaw(-90.0).map_err(|error| error.to_string())?;
        s.rotate_pitch(1000.0).map_err(|error| error.to_string())?;
        assert_eq!(s.pitch_deg, 89.9);
        let pose = s.pose();
        assert_close(pose.eye[0], 800.0, 1e-6, "pitch high eye x")?;
        assert_close(pose.eye[1], 410.0, 1e-6, "pitch high eye y")?;
        assert_close(pose.eye[2], -799.3367742108082, 1e-6, "pitch high eye z")?;

        s.reset_orientation_and_zoom();
        s.rotate_pitch(-1000.0).map_err(|error| error.to_string())?;
        assert_eq!(s.pitch_deg, 0.1);
        let pose = s.pose();
        assert_close(pose.eye[0], 800.0, 1e-5, "pitch low eye x")?;
        assert_close(pose.eye[1], 410.0, 1e-5, "pitch low eye y")?;
        assert_close(pose.eye[2], 216923.74107462933, 1e-5, "pitch low eye z")?;
        Ok(())
    }

    #[test]
    fn camera_state_set_map_clamps_pivot_and_tracks_terrain() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let map = CameraMapData::from_map(&dustbowl).map_err(|error| error.to_string())?;
        let mut state = CameraState::default();
        state.rotate_yaw(30.0).map_err(|error| error.to_string())?;
        state
            .rotate_pitch(12.5)
            .map_err(|error| error.to_string())?;
        state.zoom_by_notches(13);
        assert_eq!(state.yaw_deg, 30.0);
        assert_eq!(state.pitch_deg, 50.0);
        assert_eq!(state.height, 250.0);

        state.set_map(map);
        assert_eq!(state.pivot_x, 800.0);
        assert_eq!(state.pivot_y, 800.0);
        assert_close(state.ground_z, 30.0, 1e-9, "initial ground_z")?;
        assert_eq!(state.yaw_deg, 30.0);
        assert_eq!(state.pitch_deg, 50.0);
        assert_eq!(state.height, 250.0);

        state
            .set_pivot(-100.0, 99999.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 0.0);
        assert_eq!(state.pivot_y, 1600.0);
        assert_close(state.ground_z, 52.5, 1e-9, "clamped corner ground_z")?;

        state
            .set_pivot(1600.0, 1600.0)
            .map_err(|error| error.to_string())?;
        assert_close(state.ground_z, 51.25, 1e-9, "far corner ground_z")?;

        state
            .set_pivot(5.0, 5.0)
            .map_err(|error| error.to_string())?;
        assert_close(state.ground_z, 52.03125, 1e-9, "bilinear ground_z")?;

        state
            .set_pivot(5000.0, -500.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 1600.0);
        assert_eq!(state.pivot_y, 0.0);
        assert_close(state.ground_z, 55.0, 1e-9, "edge ground_z")?;

        state
            .set_pivot(800.0, 800.0)
            .map_err(|error| error.to_string())?;
        assert_close(state.ground_z, 30.0, 1e-9, "center ground_z")?;
        Ok(())
    }

    #[test]
    fn camera_state_pan_and_pivot_bounds_across_fixture_map() -> Result<(), String> {
        let dustbowl = parse_dustbowl()?;
        let map = CameraMapData::from_map(&dustbowl).map_err(|error| error.to_string())?;
        let mut state = CameraState::default();
        state.set_map(map);

        state.pan(50.0, -75.0).map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 850.0);
        assert_eq!(state.pivot_y, 725.0);
        assert_close(state.ground_z, 30.0, 1e-9, "pan center ground_z")?;

        state
            .pan(-10000.0, 10000.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 0.0);
        assert_eq!(state.pivot_y, 1600.0);
        assert_close(state.ground_z, 52.5, 1e-9, "pan clamp ground_z")?;

        state.pan(50.0, -75.0).map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 50.0);
        assert_eq!(state.pivot_y, 1525.0);
        assert_close(state.ground_z, 44.0625, 1e-9, "pan terrain ground_z")?;

        state
            .pan(10000.0, 10000.0)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 1600.0);
        assert_eq!(state.pivot_y, 1600.0);
        assert_close(state.ground_z, 51.25, 1e-9, "pan far ground_z")?;

        let before = state.clone();
        assert_eq!(
            state.pan(f64::NAN, 0.0),
            Err(CameraRigError::NonFiniteInput)
        );
        assert_eq!(state, before);

        state.pan(-10.0, 0.0).map_err(|error| error.to_string())?;
        assert_eq!(state.pivot_x, 1590.0);
        assert_eq!(state.pivot_y, 1600.0);
        assert_close(state.ground_z, 50.625, 1e-9, "pan inward ground_z")?;

        state
            .set_pivot(5.0, 5.0)
            .map_err(|error| error.to_string())?;
        assert_close(state.ground_z, 52.03125, 1e-9, "set_pivot fixture ground_z")?;
        Ok(())
    }
}
