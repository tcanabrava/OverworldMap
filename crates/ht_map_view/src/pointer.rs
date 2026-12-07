//! Mouse on the bare map: the wheel zooms, dragging pans, and a click is
//! reported to the host, which decides what it means.
use crate::{CameraControl, CityCamera, MIN_ZOOM};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;

#[derive(Resource)]
pub struct MapPointer {
    /// Whether the map reacts to the mouse at all right now.
    pub enabled: bool,
    /// Accept wheel zoom while leaving clicks and camera dragging to the host.
    pub zoom_only: bool,
    /// The pointer is over the host's UI, so the map ignores it.
    pub over_ui: bool,
    /// Screen position of a click (not a drag) on the bare map this frame.
    pub clicked: Option<Vec2>,
}

impl Default for MapPointer {
    fn default() -> Self {
        MapPointer {
            enabled: true,
            zoom_only: false,
            over_ui: false,
            clicked: None,
        }
    }
}

pub fn handle_map_pointer(
    mut pointer: ResMut<MapPointer>,
    mut cam: ResMut<CameraControl>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
) {
    pointer.clicked = None;
    if !pointer.enabled {
        wheel.clear();
        return;
    }
    let navigation_height = cam.ground_height;
    let over_ui = pointer.over_ui;
    let cursor = window.cursor_position();
    for ev in wheel.read() {
        if over_ui {
            continue;
        }
        let lines = match ev.unit {
            MouseScrollUnit::Line => ev.y,
            MouseScrollUnit::Pixel => ev.y / 40.0,
        };
        cam.zoom_target = Some(
            (cam.zoom_target.unwrap_or(cam.zoom) * 1.15f32.powf(-lines)).clamp(MIN_ZOOM, cam.max_zoom),
        );
    }

    if pointer.zoom_only {
        cam.press = None;
        cam.last_cursor = None;
        cam.pan = Vec2::ZERO;
        return;
    }

    let any = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
    if buttons.any_just_pressed(any)
        && !over_ui
        && let Some(c) = cursor
    {
        cam.press = Some((c, false));
    }
    if let (Some((start, dragging)), Some(c)) = (cam.press, cursor) {
        let dragging = dragging || start.distance(c) > 6.0;
        cam.press = Some((start, dragging));
        if dragging && let Some(last) = cam.last_cursor {
            let (camera, tf) = *camera;
            let on_plane = |cursor| {
                let ray = camera.viewport_to_world(tf, cursor).ok()?;
                let distance = ray
                    .intersect_plane(Vec3::Z * navigation_height, InfinitePlane3d::new(Vec3::Z))?;
                Some(ray.get_point(distance).truncate())
            };
            cam.target = None;
            // Screen y is down, world y is up.
            if let (Some(previous), Some(current)) = (on_plane(last), on_plane(c)) {
                cam.pan += previous - current;
            }
        }
    }
    if !over_ui
        && buttons.just_released(MouseButton::Left)
        && let Some((_, false)) = cam.press
    {
        pointer.clicked = cursor;
    }
    if !buttons.any_pressed(any) {
        cam.press = None;
    }
    cam.last_cursor = cursor;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<MapPointer>()
            .init_resource::<CameraControl>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<MouseWheel>()
            .add_systems(Update, handle_map_pointer);
        let window = app.world_mut().spawn(Window::default()).id();
        app.world_mut()
            .spawn((CityCamera, Camera::default(), GlobalTransform::default()));
        app.insert_resource(WindowEntity(window));
        app
    }

    #[derive(Resource)]
    struct WindowEntity(Entity);

    fn scroll(app: &mut App, y: f32) {
        let window = app.world().resource::<WindowEntity>().0;
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.,
            y,
            window,
            phase: bevy::input::touch::TouchPhase::Moved,
        });
    }

    #[test]
    fn the_wheel_sets_a_clamped_zoom_target_unless_the_pointer_is_over_ui_or_disabled() {
        let mut app = app();
        scroll(&mut app, 1.);
        app.update();
        let target = app.world().resource::<CameraControl>().zoom_target.unwrap();
        assert!(target < 1. && target >= MIN_ZOOM);
        for _ in 0..100 {
            scroll(&mut app, -1.);
        }
        app.update();
        assert_eq!(
            app.world().resource::<CameraControl>().zoom_target,
            Some(crate::MAX_ZOOM)
        );
        app.world_mut().resource_mut::<CameraControl>().zoom_target = None;
        app.world_mut().resource_mut::<MapPointer>().over_ui = true;
        scroll(&mut app, 1.);
        app.update();
        assert_eq!(app.world().resource::<CameraControl>().zoom_target, None);
        let mut pointer = app.world_mut().resource_mut::<MapPointer>();
        pointer.over_ui = false;
        pointer.enabled = false;
        scroll(&mut app, 1.);
        app.update();
        assert_eq!(app.world().resource::<CameraControl>().zoom_target, None);
    }
}
