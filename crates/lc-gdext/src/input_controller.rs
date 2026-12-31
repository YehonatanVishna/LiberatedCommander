// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::fmt;

use godot::builtin::{GString, StringName};
use godot::classes::{INode, InputEventKey, InputMap, Node};
use godot::global::Key;
use godot::obj::Singleton;
use godot::prelude::*;

use lc_data::InputDefaultsTable;

use crate::data_catalog::DataCatalog;

pub const INPUT_DEFAULTS_SCHEMA_VERSION: u32 = 1;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InputControllerError {
    MissingDatabase,
    NotConfigured,
    InvalidSchemaVersion,
    NegativeTolerance,
    EmptyActions,
    EmptyActionName,
    EmptyActionBindings,
    UnsupportedKey,
    UnsupportedModifier,
    DuplicateModifier,
    DuplicateBinding,
    EmptySelectionModifier,
    NegativeElapsed,
    InvalidInputMode,
    InvalidPointerButton,
    InvalidPointerGesture,
}

impl fmt::Display for InputControllerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDatabase => f.write_str("data catalog has no loaded database"),
            Self::NotConfigured => f.write_str("input controller is not configured"),
            Self::InvalidSchemaVersion => f.write_str("unsupported input defaults schema version"),
            Self::NegativeTolerance => f.write_str("input defaults contain a negative tolerance"),
            Self::EmptyActions => f.write_str("input defaults actions are empty"),
            Self::EmptyActionName => f.write_str("input defaults contain an empty action name"),
            Self::EmptyActionBindings => f.write_str("input defaults action has no bindings"),
            Self::UnsupportedKey => f.write_str("unsupported key binding"),
            Self::UnsupportedModifier => f.write_str("unsupported modifier"),
            Self::DuplicateModifier => f.write_str("duplicate modifier"),
            Self::DuplicateBinding => f.write_str("duplicate input binding"),
            Self::EmptySelectionModifier => f.write_str("empty selection modifier"),
            Self::NegativeElapsed => f.write_str("negative elapsed time"),
            Self::InvalidInputMode => f.write_str("invalid input mode"),
            Self::InvalidPointerButton => f.write_str("invalid pointer button"),
            Self::InvalidPointerGesture => f.write_str("invalid pointer gesture"),
        }
    }
}

impl std::error::Error for InputControllerError {}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct InputModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

impl InputModifiers {
    pub fn is_empty(&self) -> bool {
        !self.ctrl && !self.shift && !self.alt && !self.meta
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub struct InputBinding {
    pub key: Key,
    pub modifiers: InputModifiers,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InputSeedAction {
    pub action: String,
    pub bindings: Vec<InputBinding>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InputSeedPlan {
    pub actions: Vec<InputSeedAction>,
    pub binding_count: usize,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ClickDragThresholds {
    pub drag_tolerance_px: i64,
    pub drag_tolerance_ms: i64,
    pub drag_tolerance_3d: i64,
    pub double_click_ms: i64,
}

impl ClickDragThresholds {
    pub fn from_input_defaults(table: &InputDefaultsTable) -> Result<Self, InputControllerError> {
        if table.drag_tolerance_px < 0
            || table.drag_tolerance_ms < 0
            || table.drag_tolerance_3d < 0
            || table.double_click_ms < 0
        {
            return Err(InputControllerError::NegativeTolerance);
        }
        Ok(Self {
            drag_tolerance_px: table.drag_tolerance_px,
            drag_tolerance_ms: table.drag_tolerance_ms,
            drag_tolerance_3d: table.drag_tolerance_3d,
            double_click_ms: table.double_click_ms,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputDefaultsConfig {
    pub thresholds: ClickDragThresholds,
    pub prefer_selection_modifier: String,
    pub default_use_alternate_mouse: bool,
    pub right_mouse_scroll_with_alternate_mouse: bool,
}

impl InputDefaultsConfig {
    pub fn from_input_defaults(table: &InputDefaultsTable) -> Result<Self, InputControllerError> {
        let thresholds = ClickDragThresholds::from_input_defaults(table)?;
        if table.prefer_selection_modifier.trim().is_empty() {
            return Err(InputControllerError::EmptySelectionModifier);
        }
        let parsed = parse_input_modifiers(&table.prefer_selection_modifier)?;
        if parsed.is_empty() {
            return Err(InputControllerError::EmptySelectionModifier);
        }
        Ok(Self {
            thresholds,
            prefer_selection_modifier: table.prefer_selection_modifier.clone(),
            default_use_alternate_mouse: table.default_use_alternate_mouse,
            right_mouse_scroll_with_alternate_mouse: table.right_mouse_scroll_with_alternate_mouse,
        })
    }
}

pub fn parse_input_modifiers(mods: &str) -> Result<InputModifiers, InputControllerError> {
    let mut result = InputModifiers::default();
    let trimmed = mods.trim();
    if trimmed.is_empty() {
        return Ok(result);
    }
    for token in trimmed.split('+') {
        let normalized = token.trim().to_ascii_uppercase();
        if normalized.is_empty() {
            return Err(InputControllerError::UnsupportedModifier);
        }
        match normalized.as_str() {
            "CTRL" => {
                if result.ctrl {
                    return Err(InputControllerError::DuplicateModifier);
                }
                result.ctrl = true;
            }
            "SHIFT" => {
                if result.shift {
                    return Err(InputControllerError::DuplicateModifier);
                }
                result.shift = true;
            }
            "ALT" => {
                if result.alt {
                    return Err(InputControllerError::DuplicateModifier);
                }
                result.alt = true;
            }
            "META" => {
                if result.meta {
                    return Err(InputControllerError::DuplicateModifier);
                }
                result.meta = true;
            }
            _ => return Err(InputControllerError::UnsupportedModifier),
        }
    }
    Ok(result)
}

pub fn parse_input_key(key_name: &str) -> Result<Key, InputControllerError> {
    let normalized = key_name.trim().to_ascii_uppercase();
    match normalized.as_str() {
        "A" => Ok(Key::A),
        "B" => Ok(Key::B),
        "C" => Ok(Key::C),
        "D" => Ok(Key::D),
        "E" => Ok(Key::E),
        "F" => Ok(Key::F),
        "G" => Ok(Key::G),
        "H" => Ok(Key::H),
        "I" => Ok(Key::I),
        "J" => Ok(Key::J),
        "K" => Ok(Key::K),
        "L" => Ok(Key::L),
        "M" => Ok(Key::M),
        "N" => Ok(Key::N),
        "O" => Ok(Key::O),
        "P" => Ok(Key::P),
        "Q" => Ok(Key::Q),
        "R" => Ok(Key::R),
        "S" => Ok(Key::S),
        "T" => Ok(Key::T),
        "U" => Ok(Key::U),
        "V" => Ok(Key::V),
        "W" => Ok(Key::W),
        "X" => Ok(Key::X),
        "Y" => Ok(Key::Y),
        "Z" => Ok(Key::Z),
        "0" => Ok(Key::KEY_0),
        "1" => Ok(Key::KEY_1),
        "2" => Ok(Key::KEY_2),
        "3" => Ok(Key::KEY_3),
        "4" => Ok(Key::KEY_4),
        "5" => Ok(Key::KEY_5),
        "6" => Ok(Key::KEY_6),
        "7" => Ok(Key::KEY_7),
        "8" => Ok(Key::KEY_8),
        "9" => Ok(Key::KEY_9),
        "F1" => Ok(Key::F1),
        "F2" => Ok(Key::F2),
        "F3" => Ok(Key::F3),
        "F4" => Ok(Key::F4),
        "F5" => Ok(Key::F5),
        "F6" => Ok(Key::F6),
        "F7" => Ok(Key::F7),
        "F8" => Ok(Key::F8),
        "F9" => Ok(Key::F9),
        "F10" => Ok(Key::F10),
        "F11" => Ok(Key::F11),
        "F12" => Ok(Key::F12),
        "UP" => Ok(Key::UP),
        "DOWN" => Ok(Key::DOWN),
        "LEFT" => Ok(Key::LEFT),
        "RIGHT" => Ok(Key::RIGHT),
        "HOME" => Ok(Key::HOME),
        "END" => Ok(Key::END),
        "PAGEUP" => Ok(Key::PAGEUP),
        "PAGEDOWN" => Ok(Key::PAGEDOWN),
        "ESCAPE" => Ok(Key::ESCAPE),
        "ENTER" => Ok(Key::ENTER),
        "SPACE" => Ok(Key::SPACE),
        "TAB" => Ok(Key::TAB),
        "BACKSPACE" => Ok(Key::BACKSPACE),
        "INSERT" => Ok(Key::INSERT),
        "DELETE" => Ok(Key::DELETE),
        "MINUS" => Ok(Key::MINUS),
        "EQUAL" => Ok(Key::EQUAL),
        "PERIOD" => Ok(Key::PERIOD),
        "COMMA" => Ok(Key::COMMA),
        "SLASH" => Ok(Key::SLASH),
        "SEMICOLON" => Ok(Key::SEMICOLON),
        "APOSTROPHE" => Ok(Key::APOSTROPHE),
        "BRACKETLEFT" => Ok(Key::BRACKETLEFT),
        "BRACKETRIGHT" => Ok(Key::BRACKETRIGHT),
        "BACKSLASH" => Ok(Key::BACKSLASH),
        _ => Err(InputControllerError::UnsupportedKey),
    }
}

pub fn build_input_seed_plan(
    table: &InputDefaultsTable,
) -> Result<InputSeedPlan, InputControllerError> {
    if table.schema_version != INPUT_DEFAULTS_SCHEMA_VERSION {
        return Err(InputControllerError::InvalidSchemaVersion);
    }
    if table.actions.is_empty() {
        return Err(InputControllerError::EmptyActions);
    }
    let mut actions = Vec::new();
    let mut binding_count = 0usize;
    let mut seen: BTreeSet<(String, InputModifiers)> = BTreeSet::new();
    for (name, bindings) in &table.actions {
        if name.trim().is_empty() {
            return Err(InputControllerError::EmptyActionName);
        }
        if bindings.is_empty() {
            return Err(InputControllerError::EmptyActionBindings);
        }
        let mut parsed_bindings = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let key = parse_input_key(&binding.key)?;
            let modifiers = parse_input_modifiers(&binding.mods)?;
            let normalized_key = binding.key.trim().to_ascii_uppercase();
            if !seen.insert((normalized_key, modifiers)) {
                return Err(InputControllerError::DuplicateBinding);
            }
            parsed_bindings.push(InputBinding { key, modifiers });
        }
        binding_count += parsed_bindings.len();
        actions.push(InputSeedAction {
            action: name.clone(),
            bindings: parsed_bindings,
        });
    }
    Ok(InputSeedPlan {
        actions,
        binding_count,
    })
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PointerGesture {
    Click,
    Drag,
}

impl PointerGesture {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Click => "Click",
            Self::Drag => "Drag",
        }
    }

    pub fn from_name(name: &str) -> Result<Self, InputControllerError> {
        match name {
            "Click" => Ok(Self::Click),
            "Drag" => Ok(Self::Drag),
            _ => Err(InputControllerError::InvalidPointerGesture),
        }
    }
}

pub fn classify_click_or_drag(
    dx: i64,
    dy: i64,
    elapsed_ms: i64,
    thresholds: ClickDragThresholds,
) -> Result<PointerGesture, InputControllerError> {
    if thresholds.drag_tolerance_px < 0
        || thresholds.drag_tolerance_ms < 0
        || thresholds.drag_tolerance_3d < 0
        || thresholds.double_click_ms < 0
    {
        return Err(InputControllerError::NegativeTolerance);
    }
    if elapsed_ms < 0 {
        return Err(InputControllerError::NegativeElapsed);
    }
    let dx_mag = u128::from(dx.unsigned_abs());
    let dy_mag = u128::from(dy.unsigned_abs());
    let dist_sq = dx_mag * dx_mag + dy_mag * dy_mag;
    let tol = u128::from(thresholds.drag_tolerance_px.unsigned_abs());
    let tol_sq = tol * tol;
    if elapsed_ms <= thresholds.drag_tolerance_ms && dist_sq <= tol_sq {
        Ok(PointerGesture::Click)
    } else {
        Ok(PointerGesture::Drag)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Normal,
    Placement,
    TargetPower,
}

impl InputMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Placement => "Placement",
            Self::TargetPower => "TargetPower",
        }
    }

    pub fn from_name(name: &str) -> Result<Self, InputControllerError> {
        match name {
            "Normal" => Ok(Self::Normal),
            "Placement" => Ok(Self::Placement),
            "TargetPower" => Ok(Self::TargetPower),
            _ => Err(InputControllerError::InvalidInputMode),
        }
    }

    pub const fn is_modal(self) -> bool {
        matches!(self, Self::Placement | Self::TargetPower)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
}

impl PointerButton {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    pub fn from_name(name: &str) -> Result<Self, InputControllerError> {
        match name {
            "Left" => Ok(Self::Left),
            "Right" => Ok(Self::Right),
            _ => Err(InputControllerError::InvalidPointerButton),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum InputRouteDecision {
    Gui,
    ModalConfirm,
    ModalCancel,
    SelectWorld,
    ContextOrder,
    Deselect,
    BoxSelect,
    CameraScroll,
    #[default]
    None,
}

impl InputRouteDecision {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gui => "Gui",
            Self::ModalConfirm => "ModalConfirm",
            Self::ModalCancel => "ModalCancel",
            Self::SelectWorld => "SelectWorld",
            Self::ContextOrder => "ContextOrder",
            Self::Deselect => "Deselect",
            Self::BoxSelect => "BoxSelect",
            Self::CameraScroll => "CameraScroll",
            Self::None => "None",
        }
    }
}

pub fn resolve_pointer_route(
    gui_hovered: bool,
    mode: InputMode,
    button: PointerButton,
    gesture: PointerGesture,
    use_alternate_mouse: bool,
    right_mouse_scroll_with_alternate_mouse: bool,
) -> InputRouteDecision {
    if gui_hovered {
        return InputRouteDecision::Gui;
    }
    let camera_scroll = gesture == PointerGesture::Drag
        && button == PointerButton::Right
        && (!use_alternate_mouse || right_mouse_scroll_with_alternate_mouse);

    if mode.is_modal() {
        return match (button, gesture) {
            (PointerButton::Left, PointerGesture::Click) => InputRouteDecision::ModalConfirm,
            (PointerButton::Right, PointerGesture::Click) => InputRouteDecision::ModalCancel,
            (PointerButton::Right, PointerGesture::Drag) => {
                if camera_scroll {
                    InputRouteDecision::CameraScroll
                } else {
                    InputRouteDecision::None
                }
            }
            _ => InputRouteDecision::None,
        };
    }

    match gesture {
        PointerGesture::Drag => match button {
            PointerButton::Left => InputRouteDecision::BoxSelect,
            PointerButton::Right => {
                if camera_scroll {
                    InputRouteDecision::CameraScroll
                } else {
                    InputRouteDecision::None
                }
            }
        },
        PointerGesture::Click => {
            if use_alternate_mouse {
                match button {
                    PointerButton::Left => InputRouteDecision::SelectWorld,
                    PointerButton::Right => InputRouteDecision::ContextOrder,
                }
            } else {
                match button {
                    PointerButton::Left => InputRouteDecision::ContextOrder,
                    PointerButton::Right => InputRouteDecision::Deselect,
                }
            }
        }
    }
}

#[derive(GodotClass)]
#[class(base=Node)]
pub struct InputController {
    config: Option<InputDefaultsConfig>,
    input_mode: InputMode,
    seeded_action_count: usize,
    seeded_binding_count: usize,
    last_error: String,
    base: Base<Node>,
}

#[godot_api]
impl INode for InputController {
    fn init(base: Base<Node>) -> Self {
        Self {
            config: None,
            input_mode: InputMode::Normal,
            seeded_action_count: 0,
            seeded_binding_count: 0,
            last_error: String::new(),
            base,
        }
    }
}

#[godot_api]
impl InputController {
    #[func]
    pub fn configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool {
        let table = {
            let catalog_ref = catalog.bind();
            catalog_ref.database().map(|db| db.input_defaults.clone())
        };
        let Some(table) = table else {
            self.last_error = InputControllerError::MissingDatabase.to_string();
            return false;
        };

        let config = match InputDefaultsConfig::from_input_defaults(&table) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };
        let plan = match build_input_seed_plan(&table) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };

        let mut input_map = InputMap::singleton();
        for seed_action in &plan.actions {
            let name = StringName::from(seed_action.action.as_str());
            if input_map.has_action(&name) {
                input_map.erase_action(&name);
            }
            input_map.add_action(&name);
            for binding in &seed_action.bindings {
                let mut event_key = InputEventKey::new_gd();
                event_key.set_keycode(binding.key);
                event_key.set_ctrl_pressed(binding.modifiers.ctrl);
                event_key.set_shift_pressed(binding.modifiers.shift);
                event_key.set_alt_pressed(binding.modifiers.alt);
                event_key.set_meta_pressed(binding.modifiers.meta);
                let event: Gd<godot::classes::InputEvent> = event_key.upcast();
                input_map.action_add_event(&name, &event);
            }
        }

        self.seeded_action_count = plan.actions.len();
        self.seeded_binding_count = plan.binding_count;
        self.config = Some(config);
        self.input_mode = InputMode::Normal;
        self.last_error.clear();
        true
    }

    #[func]
    pub fn is_configured(&self) -> bool {
        self.config.is_some()
    }

    #[func]
    pub fn get_seeded_action_count(&self) -> i64 {
        i64::try_from(self.seeded_action_count).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_seeded_binding_count(&self) -> i64 {
        i64::try_from(self.seeded_binding_count).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_drag_tolerance_px(&self) -> i64 {
        match &self.config {
            Some(config) => config.thresholds.drag_tolerance_px,
            None => 0,
        }
    }

    #[func]
    pub fn get_drag_tolerance_ms(&self) -> i64 {
        match &self.config {
            Some(config) => config.thresholds.drag_tolerance_ms,
            None => 0,
        }
    }

    #[func]
    pub fn get_drag_tolerance_3d(&self) -> i64 {
        match &self.config {
            Some(config) => config.thresholds.drag_tolerance_3d,
            None => 0,
        }
    }

    #[func]
    pub fn get_double_click_ms(&self) -> i64 {
        match &self.config {
            Some(config) => config.thresholds.double_click_ms,
            None => 0,
        }
    }

    #[func]
    pub fn get_prefer_selection_modifier(&self) -> GString {
        match &self.config {
            Some(config) => GString::from(config.prefer_selection_modifier.as_str()),
            None => GString::from(""),
        }
    }

    #[func]
    pub fn get_default_use_alternate_mouse(&self) -> bool {
        match &self.config {
            Some(config) => config.default_use_alternate_mouse,
            None => false,
        }
    }

    #[func]
    pub fn get_right_mouse_scroll_with_alternate_mouse(&self) -> bool {
        match &self.config {
            Some(config) => config.right_mouse_scroll_with_alternate_mouse,
            None => false,
        }
    }

    #[func]
    pub fn classify_pointer(&mut self, dx: i64, dy: i64, elapsed_ms: i64) -> GString {
        let thresholds = match &self.config {
            Some(config) => config.thresholds,
            None => {
                self.last_error = InputControllerError::NotConfigured.to_string();
                return GString::from("");
            }
        };
        match classify_click_or_drag(dx, dy, elapsed_ms, thresholds) {
            Ok(gesture) => {
                self.last_error.clear();
                GString::from(gesture.name())
            }
            Err(error) => {
                self.last_error = error.to_string();
                GString::from("")
            }
        }
    }

    #[func]
    pub fn set_input_mode(&mut self, mode_name: GString) -> bool {
        let name = mode_name.to_string();
        match InputMode::from_name(&name) {
            Ok(mode) => {
                self.input_mode = mode;
                self.last_error.clear();
                true
            }
            Err(error) => {
                self.last_error = error.to_string();
                false
            }
        }
    }

    #[func]
    pub fn get_input_mode(&self) -> GString {
        GString::from(self.input_mode.name())
    }

    #[func]
    pub fn is_modal_mode(&self) -> bool {
        self.input_mode.is_modal()
    }

    #[func]
    pub fn cancel_modal_mode(&mut self) -> bool {
        self.input_mode = InputMode::Normal;
        self.last_error.clear();
        true
    }

    #[func]
    pub fn route_pointer_action(
        &mut self,
        gui_hovered: bool,
        button: GString,
        gesture: GString,
    ) -> GString {
        let (use_alternate_mouse, right_mouse_scroll_with_alternate_mouse) = match &self.config {
            Some(config) => (
                config.default_use_alternate_mouse,
                config.right_mouse_scroll_with_alternate_mouse,
            ),
            None => {
                self.last_error = InputControllerError::NotConfigured.to_string();
                return GString::from("");
            }
        };

        let button_name = button.to_string();
        let parsed_button = match PointerButton::from_name(&button_name) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return GString::from("");
            }
        };

        let gesture_name = gesture.to_string();
        let parsed_gesture = match PointerGesture::from_name(&gesture_name) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return GString::from("");
            }
        };

        let decision = resolve_pointer_route(
            gui_hovered,
            self.input_mode,
            parsed_button,
            parsed_gesture,
            use_alternate_mouse,
            right_mouse_scroll_with_alternate_mouse,
        );
        self.last_error.clear();
        GString::from(decision.name())
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const INPUT_DEFAULTS_BYTES: &[u8] =
        include_bytes!("../../lc-data/tests/fixtures/data/input_defaults.data");

    fn fixture_input_defaults() -> Result<lc_data::InputDefaultsTable, String> {
        serde_json::from_slice(INPUT_DEFAULTS_BYTES).map_err(|error| error.to_string())
    }

    fn expect_seed_plan_err(
        table: &lc_data::InputDefaultsTable,
    ) -> Result<InputControllerError, String> {
        match build_input_seed_plan(table) {
            Ok(_) => Err("expected seed plan error".to_string()),
            Err(error) => Ok(error),
        }
    }

    #[test]
    fn config_fixture_exact_thresholds_booleans_modifier() -> Result<(), String> {
        let table = fixture_input_defaults()?;
        let config =
            InputDefaultsConfig::from_input_defaults(&table).map_err(|error| error.to_string())?;
        assert_eq!(config.thresholds.drag_tolerance_px, 8);
        assert_eq!(config.thresholds.drag_tolerance_ms, 100);
        assert_eq!(config.thresholds.drag_tolerance_3d, 12);
        assert_eq!(config.thresholds.double_click_ms, 500);
        assert!(config.default_use_alternate_mouse);
        assert!(config.right_mouse_scroll_with_alternate_mouse);
        assert_eq!(config.prefer_selection_modifier, "SHIFT");
        let parsed = parse_input_modifiers(&config.prefer_selection_modifier)
            .map_err(|error| error.to_string())?;
        assert!(!parsed.ctrl);
        assert!(parsed.shift);
        assert!(!parsed.alt);
        assert!(!parsed.meta);
        assert!(!parsed.is_empty());
        Ok(())
    }

    #[test]
    fn seed_plan_fixture_counts_and_bindings() -> Result<(), String> {
        let table = fixture_input_defaults()?;
        let plan = build_input_seed_plan(&table).map_err(|error| error.to_string())?;
        assert_eq!(plan.actions.len(), 63);
        assert_eq!(plan.binding_count, 66);

        let first = plan.actions.first().ok_or("missing first action")?;
        assert_eq!(first.action, "attack_move");
        let last = plan.actions.last().ok_or("missing last action")?;
        assert_eq!(last.action, "view_last_radar_event");

        let find = |name: &str| -> Result<&InputSeedAction, String> {
            plan.actions
                .iter()
                .find(|action| action.action == name)
                .ok_or_else(|| format!("missing action {name}"))
        };

        let check_binding =
            |action_name: &str, index: usize, expected_key: Key, mods: InputModifiers| {
                let action = match find(action_name) {
                    Ok(value) => value,
                    Err(error) => return Err(error),
                };
                if action.bindings.len() <= index {
                    return Err(format!("missing binding {index} for {action_name}"));
                }
                let binding = &action.bindings[index];
                if binding.key != expected_key {
                    return Err(format!("wrong key for {action_name}[{index}]"));
                }
                if binding.modifiers != mods {
                    return Err(format!("wrong modifiers for {action_name}[{index}]"));
                }
                Ok(())
            };

        let no_mods = InputModifiers::default();
        check_binding("attack_move", 0, Key::A, no_mods)?;
        let zoom_in = find("camera_zoom_in")?;
        assert_eq!(zoom_in.bindings.len(), 2);
        assert!(zoom_in.bindings[0].key == Key::EQUAL);
        assert!(zoom_in.bindings[1].key == Key::PAGEUP);
        let zoom_out = find("camera_zoom_out")?;
        assert_eq!(zoom_out.bindings.len(), 2);
        assert!(zoom_out.bindings[0].key == Key::MINUS);
        assert!(zoom_out.bindings[1].key == Key::PAGEDOWN);
        let idle = find("idle_worker_next")?;
        assert_eq!(idle.bindings.len(), 2);
        assert!(idle.bindings[0].key == Key::PERIOD);
        assert!(!idle.bindings[0].modifiers.ctrl);
        assert!(idle.bindings[1].key == Key::I);
        assert!(idle.bindings[1].modifiers.ctrl);
        assert!(!idle.bindings[1].modifiers.shift);

        check_binding(
            "select_all_army",
            0,
            Key::A,
            InputModifiers {
                ctrl: true,
                ..InputModifiers::default()
            },
        )?;
        check_binding(
            "bookmark_1_save",
            0,
            Key::F5,
            InputModifiers {
                shift: true,
                ..InputModifiers::default()
            },
        )?;
        check_binding(
            "group_3_assign",
            0,
            Key::KEY_3,
            InputModifiers {
                ctrl: true,
                ..InputModifiers::default()
            },
        )?;
        check_binding(
            "group_3_add",
            0,
            Key::KEY_3,
            InputModifiers {
                shift: true,
                ..InputModifiers::default()
            },
        )?;
        check_binding("group_3_select", 0, Key::KEY_3, no_mods)?;
        check_binding("pause_menu", 0, Key::ESCAPE, no_mods)?;
        check_binding("camera_down", 0, Key::DOWN, no_mods)?;
        check_binding("camera_left", 0, Key::LEFT, no_mods)?;
        check_binding("view_last_radar_event", 0, Key::SPACE, no_mods)?;
        check_binding("toggle_hud", 0, Key::F9, no_mods)?;
        check_binding("camera_reset", 0, Key::HOME, no_mods)?;
        check_binding("chat_all", 0, Key::ENTER, no_mods)?;
        check_binding("camera_rotate_left", 0, Key::Q, no_mods)?;
        check_binding("evacuate", 0, Key::D, no_mods)?;
        check_binding("force_attack", 0, Key::F, no_mods)?;
        check_binding("guard", 0, Key::G, no_mods)?;
        check_binding("stop", 0, Key::S, no_mods)?;
        check_binding("scatter", 0, Key::X, no_mods)?;
        check_binding("view_command_center", 0, Key::H, no_mods)?;
        check_binding("select_builder_next", 0, Key::B, no_mods)?;
        check_binding("select_matching", 0, Key::W, no_mods)?;

        // all non-special actions have one binding
        let two_binding_actions = ["camera_zoom_in", "camera_zoom_out", "idle_worker_next"];
        for action in &plan.actions {
            if two_binding_actions.contains(&action.action.as_str()) {
                assert_eq!(action.bindings.len(), 2);
            } else {
                assert_eq!(action.bindings.len(), 1);
            }
        }
        Ok(())
    }

    #[test]
    fn parse_input_key_and_modifiers() -> Result<(), String> {
        let table = fixture_input_defaults()?;
        let mut distinct: BTreeSet<String> = BTreeSet::new();
        for bindings in table.actions.values() {
            for binding in bindings {
                distinct.insert(binding.key.clone());
            }
        }
        assert_eq!(distinct.len(), 40);
        for key in &distinct {
            parse_input_key(key).map_err(|error| error.to_string())?;
        }

        assert!(parse_input_key("  a  ").map_err(|e| e.to_string())? == Key::A);
        assert!(parse_input_key("a").map_err(|e| e.to_string())? == Key::A);
        for bad in ["", "KEY_A", "F13", "UNKNOWN"] {
            assert_eq!(
                parse_input_key(bad),
                Err(InputControllerError::UnsupportedKey)
            );
        }

        assert_eq!(
            parse_input_modifiers("").map_err(|e| e.to_string())?,
            InputModifiers::default()
        );
        let ctrl = parse_input_modifiers("CTRL").map_err(|e| e.to_string())?;
        assert!(ctrl.ctrl && !ctrl.shift && !ctrl.alt && !ctrl.meta);
        let shift = parse_input_modifiers("SHIFT").map_err(|e| e.to_string())?;
        assert!(!shift.ctrl && shift.shift && !shift.alt && !shift.meta);
        let alt = parse_input_modifiers("ALT").map_err(|e| e.to_string())?;
        assert!(!alt.ctrl && !alt.shift && alt.alt && !alt.meta);
        let meta = parse_input_modifiers("META").map_err(|e| e.to_string())?;
        assert!(!meta.ctrl && !meta.shift && !meta.alt && meta.meta);

        let combined = parse_input_modifiers("CTRL+SHIFT+ALT+META").map_err(|e| e.to_string())?;
        assert!(combined.ctrl && combined.shift && combined.alt && combined.meta);
        let reordered = parse_input_modifiers("META+ALT+SHIFT+CTRL").map_err(|e| e.to_string())?;
        assert_eq!(combined, reordered);

        assert_eq!(
            parse_input_modifiers("CTRL+CTRL"),
            Err(InputControllerError::DuplicateModifier)
        );
        assert_eq!(
            parse_input_modifiers("CTRL+"),
            Err(InputControllerError::UnsupportedModifier)
        );
        assert_eq!(
            parse_input_modifiers("FOO"),
            Err(InputControllerError::UnsupportedModifier)
        );
        assert_eq!(
            parse_input_modifiers("CTRL+FOO"),
            Err(InputControllerError::UnsupportedModifier)
        );
        Ok(())
    }

    #[test]
    fn build_input_seed_plan_rejects_invalid_inputs() -> Result<(), String> {
        let base = fixture_input_defaults()?;

        let mut table = base.clone();
        table.schema_version = 2;
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::InvalidSchemaVersion);

        let mut table = base.clone();
        table.actions.clear();
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::EmptyActions);

        let mut table = base.clone();
        table.actions.insert(
            String::new(),
            vec![lc_data::KeyBindingDef {
                key: "A".to_string(),
                mods: String::new(),
            }],
        );
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::EmptyActionName);

        let mut table = base.clone();
        table
            .actions
            .insert("empty_bindings".to_string(), Vec::new());
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::EmptyActionBindings);

        let mut table = base.clone();
        table.actions.insert(
            "bad_key".to_string(),
            vec![lc_data::KeyBindingDef {
                key: "NOPE".to_string(),
                mods: String::new(),
            }],
        );
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::UnsupportedKey);

        let mut table = base.clone();
        table.actions.insert(
            "bad_mod".to_string(),
            vec![lc_data::KeyBindingDef {
                key: "A".to_string(),
                mods: "FOO".to_string(),
            }],
        );
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::UnsupportedModifier);

        let mut table = base.clone();
        table.actions.insert(
            "dup_mod".to_string(),
            vec![lc_data::KeyBindingDef {
                key: "A".to_string(),
                mods: "CTRL+CTRL".to_string(),
            }],
        );
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::DuplicateModifier);

        let mut table = base.clone();
        table.actions.insert(
            "dup_chord".to_string(),
            vec![
                lc_data::KeyBindingDef {
                    key: "A".to_string(),
                    mods: String::new(),
                },
                lc_data::KeyBindingDef {
                    key: "  a  ".to_string(),
                    mods: String::new(),
                },
            ],
        );
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::DuplicateBinding);

        let mut table = base.clone();
        // duplicate chord across actions: attack_move already has A no mods
        table.actions.insert(
            "dup_across".to_string(),
            vec![lc_data::KeyBindingDef {
                key: "a".to_string(),
                mods: String::new(),
            }],
        );
        let error = expect_seed_plan_err(&table)?;
        assert_eq!(error, InputControllerError::DuplicateBinding);
        Ok(())
    }

    #[test]
    fn input_defaults_config_rejects_invalid() -> Result<(), String> {
        assert_eq!(
            InputControllerError::MissingDatabase.to_string(),
            "data catalog has no loaded database"
        );
        assert_eq!(
            InputControllerError::NotConfigured.to_string(),
            "input controller is not configured"
        );
        assert_eq!(
            InputControllerError::NegativeTolerance.to_string(),
            "input defaults contain a negative tolerance"
        );
        assert_eq!(
            InputControllerError::EmptySelectionModifier.to_string(),
            "empty selection modifier"
        );
        let error: &dyn std::error::Error = &InputControllerError::MissingDatabase;
        assert!(error.source().is_none());

        let base = fixture_input_defaults()?;

        let mut table = base.clone();
        table.drag_tolerance_px = -1;
        assert_eq!(
            ClickDragThresholds::from_input_defaults(&table),
            Err(InputControllerError::NegativeTolerance)
        );
        assert_eq!(
            InputDefaultsConfig::from_input_defaults(&table),
            Err(InputControllerError::NegativeTolerance)
        );

        let mut table = base.clone();
        table.drag_tolerance_ms = -1;
        assert_eq!(
            InputDefaultsConfig::from_input_defaults(&table),
            Err(InputControllerError::NegativeTolerance)
        );

        let mut table = base.clone();
        table.drag_tolerance_3d = -1;
        assert_eq!(
            InputDefaultsConfig::from_input_defaults(&table),
            Err(InputControllerError::NegativeTolerance)
        );

        let mut table = base.clone();
        table.double_click_ms = -1;
        assert_eq!(
            InputDefaultsConfig::from_input_defaults(&table),
            Err(InputControllerError::NegativeTolerance)
        );

        for value in ["", "   "] {
            let mut table = base.clone();
            table.prefer_selection_modifier = value.to_string();
            assert_eq!(
                InputDefaultsConfig::from_input_defaults(&table),
                Err(InputControllerError::EmptySelectionModifier)
            );
        }

        let mut table = base.clone();
        table.prefer_selection_modifier = "FOO".to_string();
        assert_eq!(
            InputDefaultsConfig::from_input_defaults(&table),
            Err(InputControllerError::UnsupportedModifier)
        );

        let mut table = base.clone();
        table.prefer_selection_modifier = "CTRL+CTRL".to_string();
        assert_eq!(
            InputDefaultsConfig::from_input_defaults(&table),
            Err(InputControllerError::DuplicateModifier)
        );
        Ok(())
    }

    #[test]
    fn classify_click_or_drag_boundaries() -> Result<(), String> {
        let thresholds = ClickDragThresholds {
            drag_tolerance_px: 8,
            drag_tolerance_ms: 100,
            drag_tolerance_3d: 12,
            double_click_ms: 500,
        };
        for (dx, dy, elapsed) in [(0_i64, 0_i64, 0_i64), (8, 0, 0), (0, 8, 100), (5, 6, 100)] {
            let gesture =
                classify_click_or_drag(dx, dy, elapsed, thresholds).map_err(|e| e.to_string())?;
            assert_eq!(gesture, PointerGesture::Click);
            assert_eq!(gesture.name(), "Click");
        }
        for (dx, dy, elapsed) in [(8_i64, 1_i64, 0_i64), (-8, -1, 50), (7, 7, 100)] {
            let gesture =
                classify_click_or_drag(dx, dy, elapsed, thresholds).map_err(|e| e.to_string())?;
            assert_eq!(gesture, PointerGesture::Drag);
            assert_eq!(gesture.name(), "Drag");
        }
        // exact boundary is click
        let boundary = classify_click_or_drag(8, 0, 100, thresholds).map_err(|e| e.to_string())?;
        assert_eq!(boundary, PointerGesture::Click);
        Ok(())
    }

    #[test]
    fn classify_overflow_negative_zero_thresholds() -> Result<(), String> {
        let thresholds = ClickDragThresholds {
            drag_tolerance_px: 8,
            drag_tolerance_ms: 100,
            drag_tolerance_3d: 12,
            double_click_ms: 500,
        };
        // overflow-safe
        let gesture =
            classify_click_or_drag(i64::MIN, i64::MAX, 0, thresholds).map_err(|e| e.to_string())?;
        assert_eq!(gesture, PointerGesture::Drag);

        assert_eq!(
            classify_click_or_drag(0, 0, -1, thresholds),
            Err(InputControllerError::NegativeElapsed)
        );
        // negative thresholds
        let mut bad = thresholds;
        bad.drag_tolerance_px = -1;
        assert_eq!(
            classify_click_or_drag(0, 0, 0, bad),
            Err(InputControllerError::NegativeTolerance)
        );
        assert_eq!(
            InputControllerError::NegativeElapsed.to_string(),
            "negative elapsed time"
        );
        assert_eq!(
            InputControllerError::NegativeTolerance.to_string(),
            "input defaults contain a negative tolerance"
        );

        // zero thresholds boundary
        let zero = ClickDragThresholds::default();
        assert_eq!(
            classify_click_or_drag(0, 0, 0, zero).map_err(|e| e.to_string())?,
            PointerGesture::Click
        );
        assert_eq!(
            classify_click_or_drag(1, 0, 0, zero).map_err(|e| e.to_string())?,
            PointerGesture::Drag
        );
        assert_eq!(
            classify_click_or_drag(0, 0, 1, zero).map_err(|e| e.to_string())?,
            PointerGesture::Drag
        );

        assert_eq!(
            PointerGesture::from_name("Click"),
            Ok(PointerGesture::Click)
        );
        assert_eq!(PointerGesture::from_name("Drag"), Ok(PointerGesture::Drag));
        assert_eq!(
            PointerGesture::from_name("Hold"),
            Err(InputControllerError::InvalidPointerGesture)
        );
        assert_eq!(
            InputControllerError::InvalidPointerGesture.to_string(),
            "invalid pointer gesture"
        );
        Ok(())
    }

    #[test]
    fn input_mode_button_route_names_and_defaults() -> Result<(), String> {
        assert_eq!(InputMode::default(), InputMode::Normal);
        assert_eq!(InputMode::Normal.name(), "Normal");
        assert_eq!(InputMode::Placement.name(), "Placement");
        assert_eq!(InputMode::TargetPower.name(), "TargetPower");
        assert!(!InputMode::Normal.is_modal());
        assert!(InputMode::Placement.is_modal());
        assert!(InputMode::TargetPower.is_modal());

        assert_eq!(InputMode::from_name("Normal"), Ok(InputMode::Normal));
        assert_eq!(InputMode::from_name("Placement"), Ok(InputMode::Placement));
        assert_eq!(
            InputMode::from_name("TargetPower"),
            Ok(InputMode::TargetPower)
        );
        assert_eq!(
            InputMode::from_name("Bogus"),
            Err(InputControllerError::InvalidInputMode)
        );

        assert_eq!(PointerButton::Left.name(), "Left");
        assert_eq!(PointerButton::Right.name(), "Right");
        assert_eq!(PointerButton::from_name("Left"), Ok(PointerButton::Left));
        assert_eq!(PointerButton::from_name("Right"), Ok(PointerButton::Right));
        assert_eq!(
            PointerButton::from_name("Middle"),
            Err(InputControllerError::InvalidPointerButton)
        );

        assert_eq!(PointerGesture::Click.name(), "Click");
        assert_eq!(PointerGesture::Drag.name(), "Drag");

        let names = [
            InputRouteDecision::Gui.name(),
            InputRouteDecision::ModalConfirm.name(),
            InputRouteDecision::ModalCancel.name(),
            InputRouteDecision::SelectWorld.name(),
            InputRouteDecision::ContextOrder.name(),
            InputRouteDecision::Deselect.name(),
            InputRouteDecision::BoxSelect.name(),
            InputRouteDecision::CameraScroll.name(),
            InputRouteDecision::None.name(),
        ];
        let expected = [
            "Gui",
            "ModalConfirm",
            "ModalCancel",
            "SelectWorld",
            "ContextOrder",
            "Deselect",
            "BoxSelect",
            "CameraScroll",
            "None",
        ];
        assert_eq!(names, expected);
        assert_eq!(InputRouteDecision::default(), InputRouteDecision::None);

        assert_eq!(
            InputControllerError::InvalidInputMode.to_string(),
            "invalid input mode"
        );
        assert_eq!(
            InputControllerError::InvalidPointerButton.to_string(),
            "invalid pointer button"
        );
        Ok(())
    }

    #[test]
    fn resolve_pointer_route_normal_matrix() -> Result<(), String> {
        let r = resolve_pointer_route;
        let c = PointerGesture::Click;
        let d = PointerGesture::Drag;
        let l = PointerButton::Left;
        let rr = PointerButton::Right;

        // use_alternate=true, scroll=true
        assert_eq!(
            r(true, InputMode::Normal, l, c, true, true),
            InputRouteDecision::Gui
        );
        assert_eq!(
            r(false, InputMode::Normal, l, c, true, true),
            InputRouteDecision::SelectWorld
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, c, true, true),
            InputRouteDecision::ContextOrder
        );
        assert_eq!(
            r(false, InputMode::Normal, l, d, true, true),
            InputRouteDecision::BoxSelect
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, d, true, true),
            InputRouteDecision::CameraScroll
        );

        // use_alternate=true, scroll=false
        assert_eq!(
            r(false, InputMode::Normal, l, c, true, false),
            InputRouteDecision::SelectWorld
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, c, true, false),
            InputRouteDecision::ContextOrder
        );
        assert_eq!(
            r(false, InputMode::Normal, l, d, true, false),
            InputRouteDecision::BoxSelect
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, d, true, false),
            InputRouteDecision::None
        );

        // use_alternate=false, scroll=true
        assert_eq!(
            r(false, InputMode::Normal, l, c, false, true),
            InputRouteDecision::ContextOrder
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, c, false, true),
            InputRouteDecision::Deselect
        );
        assert_eq!(
            r(false, InputMode::Normal, l, d, false, true),
            InputRouteDecision::BoxSelect
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, d, false, true),
            InputRouteDecision::CameraScroll
        );

        // use_alternate=false, scroll=false
        assert_eq!(
            r(false, InputMode::Normal, l, c, false, false),
            InputRouteDecision::ContextOrder
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, c, false, false),
            InputRouteDecision::Deselect
        );
        assert_eq!(
            r(false, InputMode::Normal, l, d, false, false),
            InputRouteDecision::BoxSelect
        );
        assert_eq!(
            r(false, InputMode::Normal, rr, d, false, false),
            InputRouteDecision::CameraScroll
        );

        // gui wins even with drag
        assert_eq!(
            r(true, InputMode::Normal, rr, d, true, false),
            InputRouteDecision::Gui
        );
        Ok(())
    }

    #[test]
    fn resolve_pointer_route_gui_modal_priority_and_error_display() -> Result<(), String> {
        let r = resolve_pointer_route;
        let c = PointerGesture::Click;
        let d = PointerGesture::Drag;
        let l = PointerButton::Left;
        let rr = PointerButton::Right;

        // GUI priority beats modal
        assert_eq!(
            r(true, InputMode::Placement, l, c, true, true),
            InputRouteDecision::Gui
        );
        assert_eq!(
            r(true, InputMode::Placement, rr, d, true, true),
            InputRouteDecision::Gui
        );
        assert_eq!(
            r(true, InputMode::TargetPower, l, c, true, true),
            InputRouteDecision::Gui
        );

        // Placement modal
        assert_eq!(
            r(false, InputMode::Placement, l, c, true, true),
            InputRouteDecision::ModalConfirm
        );
        assert_eq!(
            r(false, InputMode::Placement, rr, c, true, true),
            InputRouteDecision::ModalCancel
        );
        assert_eq!(
            r(false, InputMode::Placement, l, d, true, true),
            InputRouteDecision::None
        );
        assert_eq!(
            r(false, InputMode::Placement, rr, d, true, true),
            InputRouteDecision::CameraScroll
        );

        // TargetPower modal same
        assert_eq!(
            r(false, InputMode::TargetPower, l, c, true, true),
            InputRouteDecision::ModalConfirm
        );
        assert_eq!(
            r(false, InputMode::TargetPower, rr, c, true, true),
            InputRouteDecision::ModalCancel
        );
        assert_eq!(
            r(false, InputMode::TargetPower, l, d, true, true),
            InputRouteDecision::None
        );
        assert_eq!(
            r(false, InputMode::TargetPower, rr, d, true, true),
            InputRouteDecision::CameraScroll
        );

        // modal right-drag without scroll
        assert_eq!(
            r(false, InputMode::Placement, rr, d, true, false),
            InputRouteDecision::None
        );

        assert_eq!(
            InputControllerError::InvalidInputMode.to_string(),
            "invalid input mode"
        );
        assert_eq!(
            InputControllerError::InvalidPointerButton.to_string(),
            "invalid pointer button"
        );
        assert_eq!(
            InputControllerError::InvalidPointerGesture.to_string(),
            "invalid pointer gesture"
        );
        Ok(())
    }
}
