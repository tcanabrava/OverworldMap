//! A 3D city map for Bevy. The host supplies the city asset, camera state,
//! places, routes, weather, and lighting.
//!
//! # Load a baked city
//!
//! Add [`MapViewPlugin`] to an app with Bevy's default plugins. Set
//! [`CityView::source`] before [`MapViewSystems::LoadCity`]. Give it a stable
//! key and change the key when the asset bytes change. Set the season on
//! [`CitySource`]. Use [`MapLighting::season`] for daylight,
//! [`MapLighting::night`] for moonlight and illuminated windows, or set
//! the fields of [`MapLighting`] for a custom time of day.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use tmz_map_view::{CameraControl, CitySource, CityView, MapViewPlugin, MapViewSystems};
//! use tmz_terrain::Season;
//!
//! fn describe_city(mut city: ResMut<CityView>) {
//!     let bytes = std::fs::read("city.bin").expect("baked city");
//!     city.source = Some(CitySource {
//!         key: "my-city".into(),
//!         bytes: bytes.into(),
//!         season: Season::Summer,
//!     });
//! }
//!
//! fn frame_city(city: Res<CityView>, mut camera: ResMut<CameraControl>) {
//!     if let Some(bounds) = city.bounds
//!         && camera.bounds != Some(bounds)
//!     {
//!         camera.bounds = Some(bounds);
//!         camera.focus = (bounds.min + bounds.max) * 0.5;
//!         camera.ground_height = city.navigation_height;
//!         camera.focus_height = city.navigation_height;
//!     }
//! }
//!
//! fn main() {
//!     App::new()
//!         .add_plugins((DefaultPlugins, MapViewPlugin))
//!         .add_systems(Startup, describe_city)
//!         .add_systems(Update, frame_city
//!             .after(MapViewSystems::LoadCity)
//!             .before(MapViewSystems::DriveCamera))
//!         .run();
//! }
//! ```
//!
//! # Add interactions
//!
//! 1. Write [`MapScene`] before [`MapViewSystems::Scene`] and bump its revision
//!    when places change. Use [`ScenePlace`] markers with stable IDs for
//!    selectable locations. Convert map coordinates with [`world`].
//! 2. Read [`MapPointer`] after [`MapViewSystems::Pointer`] and use
//!    [`MapScene::pick`] to find the selected ID. Resolve that ID in the host.
//! 3. Call [`Exploration::reveal`] before [`MapViewSystems::Fog`]. Use
//!    [`RouteOverlay`] for routes, [`TravelMotion`] for moving pieces, and
//!    [`BuildingClearance::update`] to fade buildings beside visible route
//!    segments.
//!
//! HostileTakeover includes a standalone map viewer. Run it from that checkout:
//!
//! ```sh
//! cargo run --release -p ht_gui --example map_viewer -- \
//!   --terrain real_maps/manhattan/terrain.json --fit --time dusk
//! ```
//!
//! See [`MinimapImage`] for an overview of explored ground, [`LabelObstacles`]
//! for reserving screen space around UI, and [`pacing`] for reactive rendering.

pub mod bounds;
pub mod camera;
pub mod exploration;
pub mod layout;
pub mod marker_icons;
pub mod marker_mesh;
pub mod markers;
pub mod minimap;
pub mod pacing;
pub mod pointer;
pub mod renderer;
pub mod route_overlay;
pub mod scene;
pub mod travel;
pub mod weather;

pub use bounds::*;
pub use camera::*;
pub use city::*;
pub use exploration::*;
pub use layout::*;
pub use lighting::*;
pub use markers::*;
pub use minimap::*;
pub use pointer::*;
pub use renderer::{BuildingClearance, city, lighting, restoration, terrain, water};
pub use renderer::{
    BreaksWithWorld, BrokenStyle, REPAIR_MASK_SIZE, RepairMask, RepairedArea, Restoration,
    RestorationExtension, RestorationMaterialPlugin, RestorationUniform, SurfaceMaterial,
};
pub use route_overlay::*;
pub use scene::*;
pub use travel::*;
pub use weather::*;

/// Navigation overlays sit above the tallest generated tower.
pub const MAP_HEIGHT: f32 = 130.0;

/// Closest zoom (1 = one map unit per screen pixel; bigger = further away).
pub const MIN_ZOOM: f32 = 0.35;

/// Furthest zoom.
pub const MAX_ZOOM: f32 = 3.5;

/// Street names are only shown when zoomed in closer than this.
pub const STREET_LABEL_ZOOM: f32 = 0.85;

use bevy::prelude::*;

/// The crate's systems, in the order they run. Describe the map before the
/// step that reads your description.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MapViewSystems {
    /// `Update`: loads `CityView::source` when it changes.
    LoadCity,
    /// `Update`: wheel zoom, drag pan, and `MapPointer::clicked`.
    Pointer,
    /// `Update`: glides the zoom towards the wheel target.
    GlideZoom,
    /// `Update`: moves the camera to what `CameraControl` asks for.
    DriveCamera,
    /// `Update`: refreshes the fog from `Exploration`.
    Fog,
    /// `Update`: spawns and retains what `MapScene` describes.
    Scene,
    /// `Update`: building fades, weather and lighting, not ordered against the rest.
    Overlays,
    /// `PostUpdate`: moves the travelling piece and sizes the markers.
    Markers,
    /// `PostUpdate`: lays the labels out around `LabelObstacles`.
    Labels,
}

/// The whole map: camera, city, fog, places, labels, weather.
pub struct MapViewPlugin;

impl Plugin for MapViewPlugin {
    fn build(&self, app: &mut App) {
        use MapViewSystems::*;
        use renderer::{
            RepairMask, animate_route_buildings, apply_lighting, fit_shadows_to_zoom,
            prepare_windows, setup_sun, update_city, update_restoration, update_window_visibility,
        };
        renderer::register_materials(app);
        app.init_resource::<CameraControl>()
            .init_resource::<CityView>()
            .init_resource::<Exploration>()
            .init_resource::<FogView>()
            .init_resource::<MapEntityCache>()
            .init_resource::<MarkerSymbols>()
            .init_resource::<MarkerArt>()
            .init_resource::<MapScene>()
            .init_resource::<MapPointer>()
            .init_resource::<RouteOverlay>()
            .init_resource::<LabelObstacles>()
            .init_resource::<TravelMotion>()
            .init_resource::<Weather>()
            .init_resource::<MapLighting>()
            .init_resource::<Restoration>()
            .init_resource::<RepairMask>()
            .add_systems(Startup, (setup_city_camera, setup_sun, setup_markers))
            .configure_sets(
                Update,
                (LoadCity, Pointer, GlideZoom, DriveCamera, Fog, Scene).chain(),
            )
            .add_systems(
                Update,
                (
                    update_city.in_set(LoadCity),
                    handle_map_pointer.in_set(Pointer),
                    glide_zoom.in_set(GlideZoom),
                    drive_camera.in_set(DriveCamera),
                    (update_fog, cull_fogged_stands).chain().in_set(Fog),
                    sync_map_scene.in_set(Scene),
                    (
                        animate_route_buildings,
                        draw_route_overlay,
                        draw_weather,
                        apply_lighting,
                        update_restoration.after(LoadCity),
                        (prepare_windows, update_window_visibility)
                            .chain()
                            .after(LoadCity),
                        fit_shadows_to_zoom,
                    )
                        .in_set(Overlays),
                ),
            )
            .add_systems(
                PostUpdate,
                (position_moving_player, size_markers, face_camera)
                    .chain()
                    .in_set(Markers)
                    .after(bevy::camera::CameraUpdateSystems)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            )
            .add_systems(Last, pacing::keep_map_awake)
            .add_systems(
                PostUpdate,
                project_map_labels
                    .in_set(Labels)
                    .after(bevy::transform::TransformSystems::Propagate)
                    .after(bevy::camera::CameraUpdateSystems)
                    .before(bevy::ui::UiSystems::Layout),
            );
    }
}
