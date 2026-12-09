//! Rendering of a host-supplied baked city, including seasonal geometry and lighting.
mod building_fade;
pub mod city;
mod forest;
pub mod lighting;
pub mod restoration;
pub mod terrain;
pub mod water;
mod windows;

pub use building_fade::BuildingClearance;
pub use city::{CitySource, CityTerrain, CityView};
pub use lighting::MapLighting;
pub use restoration::{
    BreaksWithWorld, BrokenStyle, REPAIR_MASK_SIZE, RepairMask, RepairedArea, Restoration,
    RestorationExtension, RestorationMaterialPlugin, RestorationUniform, SurfaceMaterial,
};

pub(crate) use building_fade::animate_route_buildings;
pub(crate) use city::{CityBatchVisibility, update_city};
pub(crate) use lighting::{apply_lighting, fit_shadows_to_zoom, setup_sun};
pub(crate) use restoration::update_restoration;
pub(crate) use windows::{
    prepare as prepare_windows, update_visibility as update_window_visibility,
};

use bevy::prelude::*;

pub(crate) fn register_materials(app: &mut App) {
    bevy::asset::embedded_asset!(app, "water.wesl");
    bevy::asset::embedded_asset!(app, "terrain.wesl");
    bevy::asset::embedded_asset!(app, "surface.wesl");
    // Imported by the other shaders, so it must stay loaded.
    bevy::shader::load_shader_library!(app, "restoration.wesl");
    app.add_plugins(MaterialPlugin::<water::WaterMaterial>::default())
        .add_plugins(MaterialPlugin::<terrain::TerrainMaterial>::default())
        .add_plugins(MaterialPlugin::<restoration::SurfaceMaterial>::default())
        .add_plugins((
            restoration::RestorationMaterialPlugin::<restoration::RestorationExtension>::default(),
            restoration::RestorationMaterialPlugin::<terrain::TerrainExtension>::default(),
            restoration::RestorationMaterialPlugin::<water::WaterExtension>::default(),
        ));
}
