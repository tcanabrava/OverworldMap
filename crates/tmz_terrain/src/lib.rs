//! Generate or bake terrain for an [`tmz_map`] city graph. The output can
//! include seasonal ground, land use, roads, water, and building footprints.
//!
//! # Procedural city
//!
//! Use [`generate`] with the map and a seed. Call [`Terrain::render_ground`]
//! with a [`Season`] for ground pixels, or [`baked::bake_city`] for a reusable
//! renderer asset.
//!
//! # Your own look
//!
//! A [`theme::Theme`] sets the building styles and the land: load one from
//! JSON and bake with [`baked::bake_themed`]. Styles that need shapes other
//! than boxes and roofs name an [`architect::Architect`], code you register
//! on the theme. Landmark nodes (`tmz_map::Landmark`) keep ground clear for
//! your own models.
//!
//! # Geographic city
//!
//! Load a prepared crop with [`real::RealCity::load`]. Choose the bake
//! function for your use case:
//!
//! - [`baked::bake_geography`] for scenery on its own.
//! - [`baked::bake_city_with_sources`] for real scenery with a gameplay graph
//!   registered to the same origin and scale.
//! - [`baked::bake_city_with_positions`] when the host also supplies routing
//!   endpoint overrides keyed by gameplay location ID.
//!
//! Bake ahead of time so the host can load the saved bytes. Use
//! [`baked::load_city`] for decoded geometry and a chosen season, or
//! [`baked::load_city_bounds`] to read only the extent.

pub mod anchors;
pub mod architect;
pub mod baked;
mod cell;
mod footprint;
pub mod forest;
mod generate;
mod geom;
mod height;
mod lots;
mod massing;
mod noise;
pub mod real;
mod render;
mod street_grid;
pub mod roads;
pub mod street_routes;
pub mod theme;

pub use cell::{Cell, Shade, Style};
pub use footprint::{BuildingFootprint, roof_triangles};
pub use generate::{Terrain, generate, generate_themed};
pub(crate) use generate::generate_city;
pub use render::{Season, Surface, cell_color};

pub mod water;

#[cfg(test)]
mod fixtures {
    pub fn root() -> std::path::PathBuf {
        std::env::var_os("OVERWORLD_CITY_FIXTURES")
            .expect("set OVERWORLD_CITY_FIXTURES to the HostileTakeover checkout").into()
    }
    pub fn map() -> tmz_map::Map {
        let bytes = std::fs::read(root().join("assets/data/cities/luxembourg.json")).unwrap();
        tmz_map::Map::from(serde_json::from_slice::<tmz_map::City>(&bytes).unwrap())
    }
}
