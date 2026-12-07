//! The perspective camera: pan, zoom, glide to a target, stay over the map.
//!
//! The host says what to look at each frame (`target`, `bounds`, the heights
//! and whether the player may pan); [`drive_camera`] does the motion.

use crate::{MAP_HEIGHT, MAX_ZOOM, MIN_ZOOM, MapBounds, MapMarker, marker_size};
use bevy::prelude::*;

/// The camera that looks at the city.
#[derive(Component)]
pub struct CityCamera;

#[derive(Resource)]
pub struct CameraControl {
    pub zoom: f32,
    /// Furthest zoom available to this camera.
    pub max_zoom: f32,
    pub zoom_target: Option<f32>,
    pub roof_height: Option<f32>,
    pub focus: Vec2,
    /// Where the camera is gliding to, if anywhere.
    pub target: Option<Vec2>,
    /// Mouse position when a button went down on the map, and whether the
    /// mouse has moved enough since to count as a drag.
    pub press: Option<(Vec2, bool)>,
    pub last_cursor: Option<Vec2>,
    /// Pan requested this frame (world units).
    pub pan: Vec2,
    /// Whether the keyboard and requested pans may move the camera now.
    pub active: bool,
    /// The camera focus stays inside this rectangle.
    pub bounds: Option<MapBounds>,
    /// Height of the plane the map is navigated on.
    pub ground_height: f32,
    /// Height of what is being looked at (a roof, a moving piece).
    pub focus_height: f32,
}

impl Default for CameraControl {
    fn default() -> Self {
        CameraControl {
            zoom: 1.0,
            max_zoom: MAX_ZOOM,
            zoom_target: None,
            roof_height: None,
            focus: Vec2::ZERO,
            target: None,
            press: None,
            last_cursor: None,
            pan: Vec2::ZERO,
            active: true,
            bounds: None,
            ground_height: MAP_HEIGHT,
            focus_height: MAP_HEIGHT,
        }
    }
}

pub fn setup_city_camera(mut commands: Commands) {
    commands.spawn((
        CityCamera,
        IsDefaultUiCamera,
        Camera3d::default(),
        // Ambient occlusion needs MSAA off; SMAA smooths the edges instead.
        Msaa::Off,
        bevy::anti_alias::smaa::Smaa::default(),
        Transform::from_xyz(0.0, 0.0, 1500.0),
    ));
}

/// Glides the zoom towards a wheel target without snapping.
pub fn glide_zoom(mut cam: ResMut<CameraControl>, time: Res<Time>) {
    let dt = time.delta_secs();
    if let Some(target) = cam.zoom_target {
        cam.zoom = (cam.zoom.ln() + (target.ln() - cam.zoom.ln()) * (1. - (-12. * dt).exp())).exp();
        if (cam.zoom - target).abs() < 0.0005 {
            cam.zoom = target;
            cam.zoom_target = None;
        }
    }
}

/// Keys, pan, glide and clamp, then places the camera transform.
pub fn drive_camera(
    mut cam: ResMut<CameraControl>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    window: Single<&Window>,
    mut camera: Single<&mut Transform, With<CityCamera>>,
) {
    let dt = time.delta_secs();
    let active = cam.active;
    let mut dir = Vec2::ZERO;
    if active && keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        dir.x -= 1.0;
    }
    if active && keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        dir.x += 1.0;
    }
    if active && keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        dir.y += 1.0;
    }
    if active && keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        dir.y -= 1.0;
    }
    let mut pan = std::mem::take(&mut cam.pan);
    if !active {
        pan = Vec2::ZERO;
    }
    if dir != Vec2::ZERO {
        pan += dir.normalize() * 900.0 * cam.zoom * dt;
    }
    if pan != Vec2::ZERO {
        cam.target = None;
        cam.focus += pan;
    }
    if let Some(t) = cam.target {
        let p = cam.focus;
        let next = p.lerp(t, 1. - (-6. * dt).exp());
        cam.focus = next;
        if next.distance(t) < 1.0 {
            cam.target = None;
        }
    }
    // Keep the camera over the map.
    if let Some(bounds) = cam.bounds {
        cam.focus = cam.focus.clamp(bounds.min, bounds.max);
    }
    // A 60-degree vertical field of view gives zoom=1 one world unit per
    // screen pixel at the focus plane. Zooming in smoothly reveals facades.
    let distance = window.height() * cam.zoom / (2.0 * (std::f32::consts::PI / 6.0).tan());
    let tilt = ((1.5 - cam.zoom) / (1.5 - MIN_ZOOM)).clamp(0.0, 1.0) * 0.85;
    let navigation_height = cam.ground_height;
    let roof_height = cam.focus_height;
    // Keep roof-attached destinations centred while the camera remains above the fog plane.
    let roof_height = cam.roof_height.map_or(roof_height, |current| {
        current + (roof_height - current) * (1. - (-12. * dt).exp())
    });
    cam.roof_height = Some(roof_height);
    let focus = (cam.focus - Vec2::Y * (navigation_height - roof_height) * tilt.tan())
        .extend(navigation_height);
    let mut next = **camera;
    next.translation = focus + Vec3::new(0.0, -tilt.sin(), tilt.cos()) * distance;
    next.look_at(focus, Vec3::Y);
    camera.set_if_neq(next);
}

/// Size before hierarchy propagation so newly spawned meshes never render at unit scale.
pub fn size_markers(
    camera: Single<(&Camera, &Transform), With<CityCamera>>,
    cam: Res<CameraControl>,
    mut markers: Query<(Ref<MapMarker>, &mut Transform, &mut Visibility), Without<CityCamera>>,
    mut previous: Local<Option<(Mat4, Option<Rect>, Transform, f32)>>,
) {
    let view = (
        camera.0.clip_from_view(),
        camera.0.logical_viewport_rect(),
        *camera.1,
        cam.zoom,
    );
    let view_changed = *previous != Some(view);
    *previous = Some(view);
    let global = GlobalTransform::from(*camera.1);
    for (marker, mut tf, mut visibility) in &mut markers {
        if !view_changed && !marker.is_changed() && !tf.is_changed() && !visibility.is_changed() {
            continue;
        }
        if marker.role.marker_visible(cam.zoom)
            && let (Ok(point), Ok(unit)) = (
                camera.0.world_to_viewport(&global, tf.translation),
                camera
                    .0
                    .world_to_viewport(&global, tf.translation + Vec3::X),
            )
        {
            let scale = Vec3::splat(marker_size(marker.role) / point.distance(unit).max(0.001));
            if tf.scale != scale {
                tf.scale = scale;
            }
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_moves_toward_the_wheel_target_without_snapping() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Time::<()>::default())
            .insert_resource(CameraControl {
                zoom: 1.,
                zoom_target: Some(0.4),
                ..default()
            })
            .add_systems(Update, (glide_zoom, drive_camera).chain());
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn((CityCamera, Transform::default()));
        for i in 0..90 {
            let previous = app.world().resource::<CameraControl>().zoom;
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(1. / 60.));
            app.update();
            let current = app.world().resource::<CameraControl>().zoom;
            assert!(current <= previous && current >= 0.4);
            if i == 0 {
                assert!(current > 0.4 && current < 1.);
            }
        }
        assert_eq!(app.world().resource::<CameraControl>().zoom, 0.4);
    }

    #[test]
    fn the_focus_stays_inside_the_bounds_and_an_inactive_camera_ignores_pans() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Time::<()>::default())
            .insert_resource(CameraControl {
                pan: Vec2::new(5000., 0.),
                bounds: Some(MapBounds {
                    min: Vec2::splat(-100.),
                    max: Vec2::splat(100.),
                }),
                ..default()
            })
            .add_systems(Update, drive_camera);
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn((CityCamera, Transform::default()));
        app.update();
        assert_eq!(app.world().resource::<CameraControl>().focus, Vec2::new(100., 0.));
        let mut cam = app.world_mut().resource_mut::<CameraControl>();
        cam.active = false;
        cam.pan = Vec2::new(-5000., 0.);
        app.update();
        assert_eq!(app.world().resource::<CameraControl>().focus, Vec2::new(100., 0.));
    }
}
