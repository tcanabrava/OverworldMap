//! Sun, sky light, shadows and ambient occlusion over the city.
//!
//! The host describes the light in [`MapLighting`] (or picks a
//! [`MapLighting::season`] preset); [`apply_lighting`] moves the sun and
//! [`fit_shadows_to_zoom`] keeps the shadow cascades and occlusion radius
//! fitted to the camera's distance.

use crate::{CameraControl, CityCamera};
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::pbr::ScreenSpaceAmbientOcclusion;
use bevy::prelude::*;
use tmz_terrain::Season;

/// The light over the map. World +Y is north, +Z is up.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct MapLighting {
    /// Degrees above the horizon.
    pub sun_elevation: f32,
    /// Compass degrees the sun shines *from*: 0 north, 90 east, 180 south.
    pub sun_azimuth: f32,
    pub sun_color: Color,
    /// Lux.
    pub sun_illuminance: f32,
    /// Sky light reaching shaded sides and shadows.
    pub sky_color: Color,
    /// cd/m², as [`GlobalAmbientLight::brightness`].
    pub sky_brightness: f32,
    /// Switches on the city’s illuminated windows.
    pub city_lights: bool,
    pub shadows: bool,
    /// Darkens the sky light where buildings meet the ground and in narrow
    /// streets (screen-space ambient occlusion). Not on WebGL2/WebGPU.
    pub ambient_occlusion: bool,
}

impl Default for MapLighting {
    fn default() -> Self {
        Self::season(Season::Summer)
    }
}

impl MapLighting {
    /// An afternoon sun from the south-west at mid-European latitudes: high
    /// and warm in summer, low, cold and long-shadowed in winter. The camera
    /// looks north, so the facades it sees are lit and shadows fall to the
    /// north-east, beside the buildings rather than hidden behind them.
    pub fn season(season: Season) -> Self {
        let (elevation, sun, lux, sky, sky_brightness) = match season {
            Season::Summer => (50., Color::srgb(1.0, 0.96, 0.88), 9000., Color::srgb(0.72, 0.82, 1.0), 550.),
            Season::Spring => (40., Color::srgb(1.0, 0.98, 0.93), 9000., Color::srgb(0.76, 0.85, 1.0), 580.),
            Season::Autumn => (30., Color::srgb(1.0, 0.88, 0.74), 9000., Color::srgb(0.80, 0.80, 0.92), 560.),
            Season::Winter => (20., Color::srgb(0.92, 0.94, 1.0), 9000., Color::srgb(0.78, 0.84, 1.0), 600.),
        };
        MapLighting {
            sun_elevation: elevation,
            sun_azimuth: 235.,
            sun_color: sun,
            sun_illuminance: lux,
            sky_color: sky,
            sky_brightness,
            city_lights: false,
            shadows: true,
            ambient_occlusion: true,
        }
    }

    /// A cool moon and dimmer sky for a night chosen by the host.
    pub fn night(season: Season) -> Self {
        Self {
            sun_elevation: 32.,
            sun_azimuth: 145.,
            sun_color: Color::srgb(0.55, 0.69, 1.0),
            sun_illuminance: 420.,
            sky_color: Color::srgb(0.49, 0.62, 1.0),
            sky_brightness: 95.,
            city_lights: true,
            ..Self::season(season)
        }
    }

    /// Unit vector pointing from the ground towards the sun.
    pub fn towards_sun(&self) -> Vec3 {
        let (e, a) = (self.sun_elevation.to_radians(), self.sun_azimuth.to_radians());
        Vec3::new(e.cos() * a.sin(), e.cos() * a.cos(), e.sin())
    }
}

/// The map's sun.
#[derive(Component)]
pub struct MapSun;

pub fn setup_sun(mut commands: Commands) {
    if let Some(size) = std::env::var("XP_SHADOWMAP").ok().and_then(|v| v.parse().ok()) { commands.insert_resource(bevy::light::DirectionalLightShadowMap { size }); }
    commands.spawn((MapSun, DirectionalLight::default(), Transform::default()));
}

/// Occlusion reaches this fraction of the camera distance, so it keeps the
/// same size on screen at every zoom (about 30 map units at 1:1 zoom).
const OCCLUSION_RADIUS: f32 = 0.035;

/// Points the sun and sets the sky light when [`MapLighting`] changes.
pub fn apply_lighting(
    lighting: Res<MapLighting>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut sun: Single<(&mut DirectionalLight, &mut Transform), With<MapSun>>,
) {
    if !lighting.is_changed() {
        return;
    }
    let (light, transform) = &mut *sun;
    light.color = lighting.sun_color;
    light.illuminance = lighting.sun_illuminance;
    light.shadow_maps_enabled = lighting.shadows;
    **transform = Transform::default().looking_to(-lighting.towards_sun(), Vec3::Z);
    ambient.color = lighting.sky_color;
    ambient.brightness = lighting.sky_brightness;
}

/// Fits the shadow cascades and the occlusion radius to the camera: close
/// zooms get crisp shadows, far zooms still reach the edge of the view.
pub fn fit_shadows_to_zoom(
    mut commands: Commands,
    lighting: Res<MapLighting>,
    cam: Res<CameraControl>,
    window: Single<&Window>,
    mut cascades: Single<&mut CascadeShadowConfig, With<MapSun>>,
    camera: Single<(Entity, Option<&mut ScreenSpaceAmbientOcclusion>), With<CityCamera>>,
    mut fitted: Local<f32>,
) {
    // Same distance formula as `drive_camera`; refit on a 10% change.
    let distance = window.height() * cam.zoom / (2.0 * (std::f32::consts::PI / 6.0).tan());
    let refit = (distance - *fitted).abs() > *fitted * 0.1;
    let occlusion = ScreenSpaceAmbientOcclusion {
        radius: distance * OCCLUSION_RADIUS,
        constant_object_thickness: distance * OCCLUSION_RADIUS * 0.5,
        quality_level: match std::env::var("XP_AO").as_deref() { Ok("low") => bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel::Low, Ok("medium") => bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel::Medium, _ => default() },
    };
    let (entity, ssao) = camera.into_inner();
    match (lighting.ambient_occlusion, ssao) {
        (true, Some(mut ssao)) if refit => *ssao = occlusion,
        (true, None) => {
            commands.entity(entity).insert(occlusion);
        }
        (false, Some(_)) => {
            commands.entity(entity).remove::<ScreenSpaceAmbientOcclusion>();
        }
        _ => {}
    }
    if refit {
        *fitted = distance;
        **cascades = CascadeShadowConfigBuilder {
            num_cascades: std::env::var("XP_CASCADES").ok().and_then(|v| v.parse().ok()).unwrap_or(3),
            minimum_distance: distance * 0.3,
            first_cascade_far_bound: distance * 1.3,
            maximum_distance: distance * 3.5,
            overlap_proportion: 0.2,
        }
        .build();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_points_up_and_from_the_south_west() {
        let sun = MapLighting::season(Season::Winter).towards_sun();
        assert!((sun.length() - 1.).abs() < 1e-5);
        assert!(sun.z > 0. && sun.y < 0. && sun.x < 0.);
        let summer = MapLighting::season(Season::Summer).towards_sun();
        assert!(summer.z > sun.z, "summer sun is higher");
    }
}
