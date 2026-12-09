//! The broken world: the whole city drawn corrupted except where the host has
//! repaired it.
//!
//! Turn it on with [`Restoration::enabled`] and list the repaired areas in
//! [`Restoration::areas`]. A new area grows out from its centre at
//! [`BrokenStyle::growth`] map units per second; a removed one shrinks away.
//! Set [`Restoration::settle`] after restoring a saved game so the areas
//! appear at full size without growing.
//!
//! Geometry never changes. Ground, water, roads, buildings, trees and lit
//! windows all read one coarse repair mask and draw the broken look on the
//! GPU, so repairing costs a small texture upload while an area grows.
//!
//! # The game's own surfaces
//!
//! Meshes the game adds to the map can break with it. A plain surface uses
//! [`SurfaceMaterial`] with [`RepairMask::extension`]. A material with its
//! own shader adds the fields of [`RestorationExtension`] at bindings
//! 110..112, implements [`BreaksWithWorld`], adds
//! [`RestorationMaterialPlugin`], and calls the shared shader function:
//!
//! ```wgsl
//! import tmz_map_view::renderer::restoration::break_surface;
//!
//! let broken = break_surface(&pbr, in.world_position.xyz); // before lighting
//! out.color = vec4(out.color.rgb + broken.glow, out.color.a); // after
//! ```
use super::city::CityView;
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
    window::RequestRedraw,
};
use std::collections::BTreeMap;

/// Texels per side of the repair mask over the city bounds.
pub const REPAIR_MASK_SIZE: u32 = 256;

/// Broken or repaired, chosen by the host. Off by default: the map is real.
#[derive(Resource, Clone, Debug, Default)]
pub struct Restoration {
    /// Draw the broken world outside [`Restoration::areas`].
    pub enabled: bool,
    pub style: BrokenStyle,
    /// The parts of the city drawn as the real world.
    pub areas: Vec<RepairedArea>,
    /// Show the areas at their final size on the next frame, without growth
    /// (after loading a game). The view clears it.
    pub settle: bool,
}

impl Restoration {
    /// Adds or moves the area with this id.
    pub fn repair(&mut self, id: impl Into<String>, centre: Vec2, radius: f32) {
        let area = RepairedArea {
            id: id.into(),
            centre,
            radius,
        };
        match self.areas.iter_mut().find(|a| a.id == area.id) {
            Some(existing) => *existing = area,
            None => self.areas.push(area),
        }
    }

    /// Whether `p` lies in a repaired area (at its final size).
    pub fn is_repaired(&self, p: Vec2) -> bool {
        !self.enabled || self.areas.iter().any(|a| a.centre.distance(p) <= a.radius)
    }
}

/// A disc of the real world inside the broken one.
#[derive(Clone, Debug, PartialEq)]
pub struct RepairedArea {
    /// Stable id: the same id keeps its current size when the list changes.
    pub id: String,
    /// World position (see [`crate::world`]).
    pub centre: Vec2,
    pub radius: f32,
}

/// How the broken world looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrokenStyle {
    /// Multiplies the broken colours.
    pub tint: Color,
    /// 0 keeps the colours, 1 turns them grey before tinting.
    pub desaturate: f32,
    /// 0 keeps the brightness, 1 is black.
    pub darken: f32,
    /// 0..1: how many blocks flicker and how many lit windows die.
    pub glitch: f32,
    /// Glow along the edge of repaired areas.
    pub seam: Color,
    /// Added light of the seam; 0 hides it.
    pub seam_strength: f32,
    /// Map units per second a repaired area grows or shrinks.
    pub growth: f32,
}

impl Default for BrokenStyle {
    fn default() -> Self {
        BrokenStyle {
            tint: Color::srgb(0.78, 0.66, 1.0),
            desaturate: 0.85,
            darken: 0.35,
            glitch: 0.35,
            seam: Color::srgb(0.35, 0.95, 1.0),
            seam_strength: 0.6,
            growth: 160.,
        }
    }
}

/// The values every city shader reads; see `restoration.wesl`.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
pub struct RestorationUniform {
    pub bounds: Vec4,
    pub tint: Vec4,
    pub look: Vec4,
    pub seam: Vec4,
}

impl RestorationUniform {
    fn new(restoration: &Restoration, bounds: Option<crate::MapBounds>) -> Self {
        let Some(bounds) = bounds.filter(|_| restoration.enabled) else {
            return Self::default();
        };
        let style = restoration.style;
        let tint = style.tint.to_linear();
        let seam = style.seam.to_linear();
        RestorationUniform {
            bounds: Vec4::new(bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y),
            tint: Vec4::new(tint.red, tint.green, tint.blue, 1.),
            look: Vec4::new(
                style.desaturate.clamp(0., 1.),
                style.darken.clamp(0., 1.),
                style.glitch.clamp(0., 1.),
                0.,
            ),
            seam: Vec4::new(seam.red, seam.green, seam.blue, style.seam_strength.max(0.)),
        }
    }
}

/// The mask and uniform the map's materials are created with.
#[derive(Resource)]
pub struct RepairMask {
    image: Handle<Image>,
    uniform: RestorationUniform,
    /// id -> (centre, current radius, final radius).
    discs: BTreeMap<String, (Vec2, f32, f32)>,
    drawn_bounds: Option<crate::MapBounds>,
}

impl FromWorld for RepairMask {
    fn from_world(world: &mut World) -> Self {
        let size = REPAIR_MASK_SIZE;
        let mut image = Image::new(
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            vec![0; (size * size) as usize],
            TextureFormat::R8Unorm,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        RepairMask {
            image: world.resource_mut::<Assets<Image>>().add(image),
            uniform: RestorationUniform::default(),
            discs: BTreeMap::new(),
            drawn_bounds: None,
        }
    }
}

impl RepairMask {
    /// The broken-world bindings for a new material.
    pub fn extension(&self) -> RestorationExtension {
        RestorationExtension {
            restoration: self.uniform,
            repair_mask: self.image.clone(),
        }
    }

    /// Moves every disc towards its final radius; true when any changed.
    fn grow(&mut self, restoration: &Restoration, step: f32) -> bool {
        let mut changed = false;
        for (_, _, target) in self.discs.values_mut() {
            *target = 0.;
        }
        for area in &restoration.areas {
            let disc = self
                .discs
                .entry(area.id.clone())
                .or_insert((area.centre, 0., 0.));
            if disc.0 != area.centre {
                disc.0 = area.centre;
                changed = true;
            }
            disc.2 = area.radius.max(0.);
        }
        for (_, current, target) in self.discs.values_mut() {
            let next = if (*target - *current).abs() <= step {
                *target
            } else {
                *current + step.copysign(*target - *current)
            };
            changed |= next != *current;
            *current = next;
        }
        self.discs.retain(|_, (_, current, target)| *current > 0. || *target > 0.);
        changed
    }

    fn rasterise(&self, bounds: crate::MapBounds, data: &mut [u8]) {
        let size = REPAIR_MASK_SIZE as usize;
        let texel = bounds.size() / size as f32;
        // Soft over two texels; the shader roughens the edge further.
        let feather = texel.max_element() * 2.;
        for (i, value) in data.iter_mut().enumerate() {
            let uv = Vec2::new((i % size) as f32 + 0.5, (i / size) as f32 + 0.5) / size as f32;
            let p = bounds.point(uv);
            let repaired = self
                .discs
                .values()
                .filter(|(_, radius, _)| *radius > 0.)
                .map(|(centre, radius, _)| {
                    ((radius - centre.distance(p)) / feather + 0.5).clamp(0., 1.)
                })
                .fold(0f32, f32::max);
            *value = (repaired * 255.).round() as u8;
        }
    }
}

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, RestorationExtension>;

/// The repair mask on a city surface without a shader of its own: roads,
/// buildings, trees and lit windows.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct RestorationExtension {
    #[uniform(110)]
    pub restoration: RestorationUniform,
    #[texture(111)]
    #[sampler(112)]
    pub repair_mask: Handle<Image>,
}

/// A material extension carrying the broken-world bindings (110..112).
pub trait BreaksWithWorld: MaterialExtension {
    fn restoration(&self) -> RestorationUniform;
    fn set_restoration(&mut self, uniform: RestorationUniform);
}

impl BreaksWithWorld for RestorationExtension {
    fn restoration(&self) -> RestorationUniform {
        self.restoration
    }
    fn set_restoration(&mut self, uniform: RestorationUniform) {
        self.restoration = uniform;
    }
}

/// Keeps every `ExtendedMaterial<StandardMaterial, E>` in step with
/// [`Restoration`]. Add it once per material type, after `MapViewPlugin`.
pub struct RestorationMaterialPlugin<E>(std::marker::PhantomData<E>);

impl<E> Default for RestorationMaterialPlugin<E> {
    fn default() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<E: BreaksWithWorld> Plugin for RestorationMaterialPlugin<E> {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            sync_materials::<E>
                .after(update_restoration)
                .in_set(crate::MapViewSystems::Overlays),
        );
    }
}

/// Only materials behind the current look are touched, so settled ones keep
/// their bind groups.
fn sync_materials<E: BreaksWithWorld>(
    mask: Res<RepairMask>,
    mut materials: ResMut<Assets<ExtendedMaterial<StandardMaterial, E>>>,
) {
    let stale: Vec<_> = materials
        .iter()
        .filter(|(_, material)| material.extension.restoration() != mask.uniform)
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut material) = materials.get_mut(id) {
            material.extension.set_restoration(mask.uniform);
        }
    }
}

impl MaterialExtension for RestorationExtension {
    fn fragment_shader() -> ShaderRef {
        bevy::asset::AssetPath::from_path_buf(bevy::asset::embedded_path!("surface.wesl"))
            .with_source("embedded")
            .into()
    }
}

/// Keeps the mask and every city material in step with [`Restoration`].
pub(crate) fn update_restoration(
    time: Res<Time>,
    mut restoration: ResMut<Restoration>,
    mut mask: ResMut<RepairMask>,
    city: Res<CityView>,
    mut images: ResMut<Assets<Image>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let uniform = RestorationUniform::new(&restoration, city.bounds);
    if uniform != mask.uniform {
        mask.uniform = uniform;
        info!(
            enabled = restoration.enabled,
            areas = restoration.areas.len(),
            "map restoration look changed"
        );
    }
    let Some(bounds) = city.bounds.filter(|_| restoration.enabled) else {
        return;
    };
    let step = if restoration.settle {
        f32::INFINITY
    } else {
        restoration.style.growth.max(0.) * time.delta_secs()
    };
    if restoration.settle {
        restoration.bypass_change_detection().settle = false;
    }
    let grown = mask.grow(&restoration, step);
    if !grown && mask.drawn_bounds == Some(bounds) {
        return;
    }
    mask.drawn_bounds = Some(bounds);
    if let Some(mut image) = images.get_mut(&mask.image)
        && let Some(data) = image.data.as_mut()
    {
        mask.rasterise(bounds, data);
    }
    redraw.write(RequestRedraw);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MapBounds;

    fn bounds() -> MapBounds {
        MapBounds {
            min: Vec2::splat(-1280.),
            max: Vec2::splat(1280.),
        }
    }

    fn mask() -> RepairMask {
        RepairMask {
            image: default(),
            uniform: default(),
            discs: BTreeMap::new(),
            drawn_bounds: None,
        }
    }

    fn texel(data: &[u8], p: Vec2) -> u8 {
        let size = REPAIR_MASK_SIZE as usize;
        let uv = bounds().uv(p);
        data[(uv.y * size as f32) as usize * size + (uv.x * size as f32) as usize]
    }

    #[test]
    fn areas_grow_from_their_centre_and_shrink_away() {
        let mut restoration = Restoration {
            enabled: true,
            ..default()
        };
        restoration.repair("plaza", Vec2::new(100., -200.), 300.);
        let mut mask = mask();
        assert!(mask.grow(&restoration, 100.));
        assert_eq!(mask.discs["plaza"].1, 100.);
        assert!(mask.grow(&restoration, 1000.));
        assert_eq!(mask.discs["plaza"].1, 300.);
        assert!(!mask.grow(&restoration, 1000.));

        let mut data = vec![0; (REPAIR_MASK_SIZE * REPAIR_MASK_SIZE) as usize];
        mask.rasterise(bounds(), &mut data);
        assert_eq!(texel(&data, Vec2::new(100., -200.)), 255);
        assert_eq!(texel(&data, Vec2::new(100., 200.)), 0);
        assert!(restoration.is_repaired(Vec2::new(100., 0.)));
        assert!(!restoration.is_repaired(Vec2::new(100., 200.)));

        restoration.areas.clear();
        assert!(mask.grow(&restoration, 200.));
        assert_eq!(mask.discs["plaza"].1, 100.);
        assert!(mask.grow(&restoration, 200.));
        assert!(mask.discs.is_empty());
    }

    #[test]
    fn the_shaders_see_nothing_broken_until_enabled() {
        let mut restoration = Restoration::default();
        assert_eq!(
            RestorationUniform::new(&restoration, Some(bounds())),
            RestorationUniform::default()
        );
        assert!(restoration.is_repaired(Vec2::ZERO));
        restoration.enabled = true;
        let uniform = RestorationUniform::new(&restoration, Some(bounds()));
        assert_eq!(uniform.tint.w, 1.);
        assert_eq!(uniform.bounds, Vec4::new(-1280., -1280., 1280., 1280.));
        assert!(!restoration.is_repaired(Vec2::ZERO));
    }
}
