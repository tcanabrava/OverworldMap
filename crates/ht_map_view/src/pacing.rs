//! Full frame rate only while the map moves.
//!
//! Bevy redraws continuously by default, which keeps a laptop GPU busy and
//! its fan running over a still map. A host can insert [`reactive`]
//! settings instead: input wakes the app, [`keep_map_awake`] (added by
//! `MapViewPlugin`) asks for full-rate frames shortly after input and while
//! the camera glides or a piece travels, and otherwise the app ticks at the
//! idle rate. Hosts with their own animations request redraws the same way
//! (`RequestRedraw`). In continuous mode the extra requests are harmless.
use crate::{CameraControl, TravelMotion};
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy::winit::{UpdateMode, WinitSettings};
use std::time::Duration;

/// Hover effects and tweens finish within this after the last input.
pub const AWAKE_AFTER_INPUT: f32 = 1.5;

/// Update on input or redraw requests, else `idle_fps` while focused and
/// `unfocused_fps` in the background.
pub fn reactive(idle_fps: f32, unfocused_fps: f32) -> WinitSettings {
    WinitSettings {
        focused_mode: UpdateMode::reactive(Duration::from_secs_f32(1. / idle_fps)),
        unfocused_mode: UpdateMode::reactive_low_power(Duration::from_secs_f32(1. / unfocused_fps)),
    }
}

/// Keys, buttons, wheel and pointer movement this frame.
#[derive(SystemParam)]
pub struct RecentInput<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    cursor: MessageReader<'w, 's, CursorMoved>,
}

impl RecentInput<'_, '_> {
    pub fn any(&mut self) -> bool {
        // Drain both readers every frame, so old messages never count later.
        let moved = self.wheel.read().count() + self.cursor.read().count() > 0;
        moved
            || self.keys.get_pressed().len() > 0
            || self.keys.get_just_released().len() > 0
            || self.buttons.get_pressed().len() > 0
            || self.buttons.get_just_released().len() > 0
    }
}

/// Requests the next frame right away after input or while the map moves.
pub fn keep_map_awake(
    time: Res<Time<Real>>,
    mut input: RecentInput,
    cam: Res<CameraControl>,
    travel: Res<TravelMotion>,
    mut last_input: Local<f32>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let now = time.elapsed_secs();
    if input.any() {
        *last_input = now;
    }
    let moving = cam.target.is_some() || cam.zoom_target.is_some() || travel.busy();
    if moving || now - *last_input < AWAKE_AFTER_INPUT {
        redraw.write(RequestRedraw);
    }
}
