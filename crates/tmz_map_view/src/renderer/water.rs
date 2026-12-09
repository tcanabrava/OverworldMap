//! GPU water ripples on build-time vector geometry.
use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use super::restoration::{BreaksWithWorld, RestorationExtension, RestorationUniform};
pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterExtension {
    #[uniform(100)]
    pub waves: Vec4,
    /// Linear deep and shallow colours, from the baked city.
    #[uniform(101)]
    pub colors: [Vec4; 2],
    /// The broken world (see [`crate::Restoration`]).
    #[uniform(110)]
    pub restoration: RestorationUniform,
    #[texture(111)]
    #[sampler(112)]
    pub repair_mask: Handle<Image>,
}
impl BreaksWithWorld for WaterExtension {
    fn restoration(&self) -> RestorationUniform {
        self.restoration
    }
    fn set_restoration(&mut self, uniform: RestorationUniform) {
        self.restoration = uniform;
    }
}

impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        bevy::asset::AssetPath::from_path_buf(bevy::asset::embedded_path!("water.wesl"))
            .with_source("embedded")
            .into()
    }
}
pub fn material(colors: [[f32; 4]; 2], restoration: RestorationExtension) -> WaterMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::srgb(0.025, 0.38, 0.65),
            perceptual_roughness: 0.23,
            metallic: 0.12,
            ..default()
        },
        extension: WaterExtension {
            waves: Vec4::new(0.15, 0.0, 0.0, 0.0),
            colors: colors.map(Vec4::from),
            restoration: restoration.restoration,
            repair_mask: restoration.repair_mask,
        },
    }
}
