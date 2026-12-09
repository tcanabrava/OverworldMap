//! Ground detail: per-surface noise and bumps over the baked ground colours.
//!
//! The baked ground texture is coarse (one texel per few map units) and
//! flat. [`TerrainMaterial`] keeps it as the large-scale colour and adds
//! world-tiled detail for each `tmz_terrain::Surface` (grass, tree crowns,
//! fields, paving, soil), so the ground stays sharp at close zoom. The
//! patterns are procedural: no texture assets.
//!
//! Procedural cities also bake their fields as shapes
//! (`tmz_terrain::baked::BakedFields`): the ground then holds each field's
//! plain colour, and the shader finds which field a point lies in from the
//! interpolated street-grid coordinates, drawing field edges, hedges,
//! tracks and furrows sharp at any zoom.
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat},
    shader::ShaderRef,
};
use super::restoration::{BreaksWithWorld, RestorationExtension, RestorationUniform};
use tmz_terrain::{Season, baked::{BakedFields, SceneColors}};

/// Field table entries per row of its texture.
const TABLE_WIDTH: u32 = 2048;

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct TerrainExtension {
    /// x: colour variation, y: bump strength, z: snow (0..1, calmer grass).
    #[uniform(100)]
    pub detail: Vec4,
    /// One `tmz_terrain::Surface` per ground texel (`R8Uint`).
    #[texture(101, sample_type = "u_int")]
    pub surface: Handle<Image>,
    /// The ground colours again, read texel by texel at field edges.
    #[texture(102)]
    pub ground: Handle<Image>,
    /// Per ground texel: 0, or 1 + the field drawing it (`R32Uint`).
    #[texture(103, sample_type = "u_int")]
    pub field_ids: Handle<Image>,
    /// Street-grid coordinates on a coarse lattice (`Rg32Float`).
    #[texture(104, sample_type = "float", filterable = false)]
    pub field_uv: Handle<Image>,
    /// Two texels per field: rectangle, then flags and furrow period.
    #[texture(105, sample_type = "float", filterable = false)]
    pub field_table: Handle<Image>,
    /// Linear hedge colour (w: map units per ground texel), track colour
    /// (w: 1 when there are fields), x: ground texels per lattice step, and
    /// the farmyard colour.
    #[uniform(106)]
    pub field_colors: [Vec4; 4],
    /// The broken world (see [`crate::Restoration`]).
    #[uniform(110)]
    pub restoration: RestorationUniform,
    #[texture(111)]
    #[sampler(112)]
    pub repair_mask: Handle<Image>,
}

/// GPU images for a city's fields, or 1 x 1 stand-ins without any.
pub struct FieldImages {
    pub step: f32,
    pub ids: Handle<Image>,
    pub uv: Handle<Image>,
    pub table: Handle<Image>,
    pub enabled: bool,
}

impl FieldImages {
    pub fn new(images: &mut Assets<Image>, fields: Option<BakedFields>, width: u32, height: u32) -> Self {
        let image = |images: &mut Assets<Image>, w: u32, h: u32, format: TextureFormat, data: Vec<u8>| {
            let mut image = Image::new(
                Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                TextureDimension::D2,
                data,
                format,
                RenderAssetUsages::RENDER_WORLD,
            );
            image.sampler = ImageSampler::nearest();
            images.add(image)
        };
        let Some(fields) = fields else {
            return FieldImages {
                ids: image(images, 1, 1, TextureFormat::R32Uint, vec![0; 4]),
                uv: image(images, 1, 1, TextureFormat::Rg32Float, vec![0; 8]),
                table: image(images, 1, 1, TextureFormat::Rgba32Float, vec![0; 16]),
                enabled: false,
                step: 1.0,
            };
        };
        let ids = fields.ids.iter().flat_map(|id| id.to_le_bytes()).collect();
        let uv = fields.uv.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let entries = (fields.table.len() as u32).max(1);
        let (w, h) = (entries.min(TABLE_WIDTH), entries.div_ceil(TABLE_WIDTH));
        let mut table: Vec<u8> = fields.table.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        table.resize((w * h * 16) as usize, 0);
        FieldImages {
            ids: image(images, width, height, TextureFormat::R32Uint, ids),
            uv: image(images, fields.lattice[0], fields.lattice[1], TextureFormat::Rg32Float, uv),
            table: image(images, w, h, TextureFormat::Rgba32Float, table),
            enabled: true,
            step: fields.step as f32,
        }
    }
}

impl BreaksWithWorld for TerrainExtension {
    fn restoration(&self) -> RestorationUniform {
        self.restoration
    }
    fn set_restoration(&mut self, uniform: RestorationUniform) {
        self.restoration = uniform;
    }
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

pub fn material(
    ground: Handle<Image>,
    surface: Handle<Image>,
    fields: FieldImages,
    texel: f32,
    colors: &SceneColors,
    season: Season,
    restoration: RestorationExtension,
) -> TerrainMaterial {
    let snow = if season == Season::Winter { 1.0 } else { 0.0 };
    let linear = |[r, g, b, _]: [f32; 4], w: f32| Vec4::new(r, g, b, w);
    ExtendedMaterial {
        base: StandardMaterial {
            base_color_texture: Some(ground.clone()),
            perceptual_roughness: 1.0,
            ..default()
        },
        extension: TerrainExtension {
            detail: Vec4::new(1.0, 1.0, snow, if std::env::var("XP_FLAT").is_ok() { 1.0 } else { 0.0 }),
            surface,
            ground,
            field_ids: fields.ids,
            field_uv: fields.uv,
            field_table: fields.table,
            field_colors: [
                linear(colors.hedge, texel),
                linear(colors.track, if fields.enabled { 1.0 } else { 0.0 }),
                Vec4::new(fields.step, 0.0, 0.0, 0.0),
                linear(colors.yard, 0.0),
            ],
            restoration: restoration.restoration,
            repair_mask: restoration.repair_mask,
        },
    }
}
