//! Falling snow / leaves / petals over the explored map.

use crate::{CameraControl, CityCamera, Exploration};
use bevy::prelude::*;

/// Falling snow / leaves / petals, depending on the season. Positions are in
/// screen space and converted to world space every frame.
#[derive(Resource, Default)]
pub struct Weather {
    /// What is falling; the host sets it (for example per season).
    pub style: WeatherStyle,
    /// Screen space kept clear: nothing is drawn above `top` or within
    /// `right` of the right edge (HUD and side panel).
    pub top: f32,
    pub right: f32,
    particles: Vec<(Vec2, f32, f32)>,
    seed: u32,
}

#[derive(Clone, Copy, PartialEq)]
pub struct WeatherStyle {
    pub color: Color,
    /// Particle radius in screen pixels.
    pub radius: f32,
    /// Fall speed in screen pixels per second.
    pub speed: f32,
    pub count: usize,
}

impl Default for WeatherStyle {
    fn default() -> Self {
        WeatherStyle {
            color: Color::NONE,
            radius: 0.,
            speed: 0.,
            count: 0,
        }
    }
}

impl Weather {
    fn rand(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }
}

pub fn draw_weather(
    mut gizmos: Gizmos,
    mut weather: ResMut<Weather>,
    cam: Res<CameraControl>,
    exploration: Res<Exploration>,
    time: Res<Time>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
) {
    let size = Vec2::new(window.width(), window.height());
    let (camera, tf) = *camera;
    let WeatherStyle {
        color,
        radius,
        speed,
        count,
    } = weather.style;
    let (top, right) = (weather.top, weather.right);
    while weather.particles.len() < count {
        let p = Vec2::new(weather.rand() * size.x, weather.rand() * size.y);
        let s = speed * (0.6 + weather.rand() * 0.8);
        let ph = weather.rand() * std::f32::consts::TAU;
        weather.particles.push((p, s, ph));
    }
    weather.particles.truncate(count);
    let dt = time.delta_secs();
    let t = time.elapsed_secs();

    for (p, s, ph) in weather.particles.iter_mut() {
        p.y += *s * dt;
        p.x += (t + *ph).sin() * 12.0 * dt;
        if p.y > size.y {
            p.y = top;
        }
        if p.x < size.x - right
            && p.y > top
            && let Ok(ray) = camera.viewport_to_world(tf, *p)
            && let Some(distance) = ray.intersect_plane(
                Vec3::Z * (cam.ground_height + 10.0),
                InfinitePlane3d::new(Vec3::Z),
            )
        {
            let at = ray.get_point(distance);
            if !exploration.visible(at.truncate()) {
                continue;
            }
            let scale = distance * 2.0 * (std::f32::consts::PI / 6.0).tan() / size.y;
            gizmos.circle(Isometry3d::new(at, tf.rotation()), radius * scale, color);
        }
    }
}
