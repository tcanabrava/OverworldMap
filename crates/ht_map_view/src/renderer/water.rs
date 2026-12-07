//! GPU water ripples on build-time vector geometry.
use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterExtension {
    #[uniform(100)]
    pub waves: Vec4,
}
impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        bevy::asset::AssetPath::from_path_buf(bevy::asset::embedded_path!("water.wesl"))
            .with_source("embedded")
            .into()
    }
}
pub fn material() -> WaterMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::srgb(0.025, 0.38, 0.65),
            perceptual_roughness: 0.23,
            metallic: 0.12,
            ..default()
        },
        extension: WaterExtension {
            waves: Vec4::new(0.15, 0.0, 0.0, 0.0),
        },
    }
}
