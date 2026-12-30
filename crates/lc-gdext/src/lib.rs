// SPDX-License-Identifier: GPL-3.0-or-later
//! Godot 4 GDExtension entry crate bridging `lc-sim` to Godot nodes.

mod camera_rig;
mod data_catalog;

use godot::classes::{INode3D, Label3D, Node3D};
use godot::obj::WithBaseField;
use godot::prelude::*;
use lc_sim::World;

pub use camera_rig::{
    CAMERA_DEGREES_PER_TURN, CameraMapData, CameraPose, CameraRig, CameraRigError, CameraSettings,
    CameraState, MAX_CAMERA_COORD_ABS, parse_plain_decimal_f64,
};
pub use data_catalog::DataCatalog;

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
    base: Base<Node3D>,
}

const TICK_SECONDS: f64 = 1.0 / 30.0;
const MAX_STEPS_PER_FRAME: i32 = 8;

#[godot_api]
impl INode3D for SimRoot {
    fn init(base: Base<Node3D>) -> Self {
        Self {
            world: World::new(0x4C43_2026_0000_0001, 3, 10_000),
            accumulator: 0.0,
            paused: false,
            initialized_once: false,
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
