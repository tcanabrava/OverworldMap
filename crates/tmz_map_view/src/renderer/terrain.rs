//! Ground detail: per-surface noise and bumps over the baked ground colours.
//!
//! The baked ground texture is coarse (one texel per few map units) and
//! flat. [`TerrainMaterial`] keeps it as the large-scale colour and adds
//! world-tiled detail for each `tmz_terrain::Surface` (grass, tree crowns,
//! fields, paving, soil), so the ground stays sharp at close zoom. The
//! patterns are procedural: no texture assets.
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat},
    shader::ShaderRef,
};
use tmz_terrain::Season;

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct TerrainExtension {
    /// x: colour variation, y: bump strength, z: snow (0..1, calmer grass).
    #[uniform(100)]
    pub detail: Vec4,
    /// One `tmz_terrain::Surface` per ground texel (`R8Uint`).
    #[texture(101, sample_type = "u_int")]
    pub surface: Handle<Image>,
}

impl MaterialExtension for TerrainExtension {
    fn fragment_shader() -> ShaderRef {
        bevy::asset::AssetPath::from_path_buf(bevy::asset::embedded_path!("terrain.wesl"))
            .with_source("embedded")
            .into()
    }
}

/// The surface layer as an integer texture the shader reads texel by texel.
pub fn surface_image(width: u32, height: u32, surface: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        surface,
        TextureFormat::R8Uint,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

pub fn material(ground: Handle<Image>, surface: Handle<Image>, season: Season) -> TerrainMaterial {
    let snow = if season == Season::Winter { 1.0 } else { 0.0 };
    ExtendedMaterial {
        base: StandardMaterial {
            base_color_texture: Some(ground),
            perceptual_roughness: 1.0,
            ..default()
        },
        extension: TerrainExtension {
            detail: Vec4::new(1.0, 1.0, snow, if std::env::var("XP_FLAT").is_ok() { 1.0 } else { 0.0 }),
            surface,
        },
    }
}
