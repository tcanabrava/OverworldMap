//! A baked city (`tmz_terrain::baked`) as Bevy meshes: ground, water and
//! buildings in a season's colours. The host only says which city.
use super::building_fade::{FadedBuildings, RouteBuildings, city_mesh, empty_city_mesh};
use super::terrain::{FieldImages, TerrainMaterial, material as terrain_material, surface_image};
use super::restoration::{RepairMask, SurfaceMaterial};
use super::{forest, water};
use crate::{MapBounds, world};
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use tmz_terrain::{
    Season,
    baked::{BakedPlace, GroundMesh, load_city, palette::ROAD},
    street_routes::StreetRoutes,
};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Which city to show. Changing `key` or `season` reloads it.
#[derive(Clone)]
pub struct CitySource {
    pub key: String,
    /// The output of `tmz_terrain::baked::bake_city`.
    pub bytes: Cow<'static, [u8]>,
    pub season: Season,
}

#[derive(Resource, Default)]
pub struct CityView {
    /// Set by the host; [`update_city`] loads it.
    pub source: Option<CitySource>,
    loaded: Option<(String, Season)>,
    /// Goes up every time a city is loaded.
    pub revision: u64,
    pub streets: Arc<StreetRoutes>,
    pub navigation_height: f32,
    pub bounds: Option<MapBounds>,
    /// A 160 x 160 RGBA overview of the ground and water.
    pub minimap: Arc<Vec<[u8; 4]>>,
    pub places: Arc<Vec<BakedPlace>>,
    meshes: Vec<Handle<Mesh>>,
    materials: Vec<Handle<SurfaceMaterial>>,
    terrain_material: Option<Handle<TerrainMaterial>>,
    image: Option<Handle<Image>>,
    surface: Option<Handle<Image>>,
}

#[derive(Component)]
pub struct CityTerrain;

#[derive(Component)]
struct CullableCityBatch;

/// Applies an external occlusion test to the building and forest batches.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct CityBatchVisibility<'w, 's> {
    batches: Query<'w, 's, (&'static Aabb, &'static mut Visibility), With<CullableCityBatch>>,
}

impl CityBatchVisibility<'_, '_> {
    pub(crate) fn cull(&mut self, mut occluded: impl FnMut(Aabb) -> bool) {
        for (bounds, mut visibility) in &mut self.batches {
            visibility.set_if_neq(if occluded(*bounds) {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
}

/// The material stores a city is drawn with.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CityMaterials<'w, 's> {
    surface: ResMut<'w, Assets<SurfaceMaterial>>,
    mask: Res<'w, RepairMask>,
    terrain: ResMut<'w, Assets<TerrainMaterial>>,
    water: ResMut<'w, Assets<water::WaterMaterial>>,
    water_handle: Local<'s, Option<Handle<water::WaterMaterial>>>,
}

pub fn update_city(
    mut commands: Commands,
    mut view: ResMut<CityView>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    roots: Query<Entity, (With<CityTerrain>, Without<ChildOf>)>,
    mut materials: CityMaterials,
) {
    let Some(source) = view.source.clone() else {
        return;
    };
    let key = (source.key.clone(), source.season);
    if view.loaded.as_ref() == Some(&key) {
        return;
    }
    let season = source.season;
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    for handle in view.meshes.drain(..) {
        meshes.remove(handle.id());
    }
    for handle in view.materials.drain(..) {
        materials.surface.remove(handle.id());
    }
    if let Some(handle) = view.terrain_material.take() {
        materials.terrain.remove(handle.id());
    }
    for handle in [view.image.take(), view.surface.take()]
        .into_iter()
        .flatten()
    {
        images.remove(handle.id());
    }
    let mut city = load_city(&source.bytes, season).expect("baked city asset is valid");
    let texel = city.size[0] / city.width as f32;
    let fields = FieldImages::new(&mut images, city.fields.take(), city.width, city.height);
    view.navigation_height = city.navigation_height;
    let centre = world(city.centre);
    let half = Vec2::from(city.size) * 0.5;
    view.bounds = Some(MapBounds {
        min: centre - half,
        max: centre + half,
    });
    view.minimap = Arc::new(
        (0..160 * 160)
            .map(|i| {
                let x = (i % 160) * city.width as usize / 160;
                let y = (i / 160) * city.height as usize / 160;
                let at = (y * city.width as usize + x) * 4;
                if city.water_mask[i] != 0 {
                    [24, 132, 184, 255]
                } else {
                    city.ground[at..at + 4].try_into().unwrap()
                }
            })
            .collect(),
    );
    view.places = Arc::new(city.places);
    view.streets = Arc::new(city.streets);
    let mut image = Image::new(
        Extent3d {
            width: city.width,
            height: city.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        city.ground,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    let image = images.add(image);
    let surface = images.add(surface_image(city.width, city.height, city.surface));
    let ground_material =
        materials
            .terrain
            .add(terrain_material(
                image.clone(),
                surface.clone(),
                fields,
                texel,
                &city.colors,
                season,
                materials.mask.extension(),
            ));
    let mut handles = Vec::new();
    for tile in ground_tiles(city.ground_mesh) {
        let mut ground = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        ground.insert_attribute(Mesh::ATTRIBUTE_POSITION, tile.positions);
        ground.insert_attribute(Mesh::ATTRIBUTE_NORMAL, tile.normals);
        ground.insert_attribute(Mesh::ATTRIBUTE_UV_0, tile.uvs);
        ground.insert_indices(bevy::mesh::Indices::U32(tile.indices));
        let handle = meshes.add(ground);
        commands.spawn((
            CityTerrain,
            Mesh3d(handle.clone()),
            MeshMaterial3d(ground_material.clone()),
            Transform::default(),
            Pickable::IGNORE,
            bevy::light::NotShadowCaster,
        ));
        handles.push(handle);
    }
    let building_material = materials.surface.add(SurfaceMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.9,
            ..default()
        },
        extension: materials.mask.extension(),
    });
    let faded_material = materials.surface.add(SurfaceMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.9,
            ..default()
        },
        extension: materials.mask.extension(),
    });
    if !city.water.positions.is_empty() {
        let mut water = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        water.insert_attribute(Mesh::ATTRIBUTE_POSITION, city.water.positions);
        water.insert_attribute(Mesh::ATTRIBUTE_NORMAL, city.water.normals);
        let handle = meshes.add(water);
        let CityMaterials {
            water,
            water_handle,
            mask,
            ..
        } = &mut materials;
        let material = water_handle
            .get_or_insert_with(|| water.add(water::material(city.colors.water, mask.extension())))
            .clone();
        if let Some(mut existing) = water.get_mut(&material) {
            existing.extension.colors = city.colors.water.map(Vec4::from);
        }
        commands.spawn((
            CityTerrain,
            Mesh3d(handle.clone()),
            MeshMaterial3d(material),
            Transform::default(),
            Pickable::IGNORE,
            bevy::light::NotShadowCaster,
        ));
        handles.push(handle);
    }
    let palette = std::mem::take(&mut city.palette);
    let mut road_material = None;
    for baked in city.meshes {
        if !baked.indices.is_empty() {
            // Indexed road batches all use one palette entry. Store it once in
            // the material and move the baked buffers directly into the mesh.
            let material = road_material.get_or_insert_with(|| {
                let [r, g, b, a] = palette[ROAD as usize];
                materials.surface.add(SurfaceMaterial {
                    base: StandardMaterial {
                        base_color: Color::linear_rgba(r, g, b, a),
                        perceptual_roughness: 0.9,
                        ..default()
                    },
                    extension: materials.mask.extension(),
                })
            });
            let mut mesh = Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            );
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, baked.positions);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, baked.normals);
            mesh.insert_indices(bevy::mesh::Indices::U16(baked.indices));
            let handle = meshes.add(mesh);
            commands.spawn((
                CityTerrain,
                Mesh3d(handle.clone()),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Pickable::IGNORE,
                bevy::light::NotShadowCaster,
            ));
            handles.push(handle);
            continue;
        }
        let colors: Vec<_> = baked.palette.iter().map(|i| palette[*i as usize]).collect();
        let mesh = city_mesh(&baked.positions, &baked.normals, &colors);
        let handle = meshes.add(mesh);
        let entity = commands
            .spawn((
                CityTerrain,
                Mesh3d(handle.clone()),
                MeshMaterial3d(building_material.clone()),
                Transform::default(),
                Pickable::IGNORE,
            ))
            .id();
        if baked.buildings.is_empty() {
            // Roads lie on the ground; their shadows would be invisible.
            commands.entity(entity).insert(bevy::light::NotShadowCaster);
        } else if let Some(bounds) =
            Aabb::enclosing(baked.positions.iter().copied().map(Vec3::from_array))
        {
            let faded = meshes.add(empty_city_mesh());
            commands.spawn((
                CityTerrain,
                ChildOf(entity),
                bounds,
                Visibility::Hidden,
                FadedBuildings,
                Mesh3d(faded.clone()),
                MeshMaterial3d(faded_material.clone()),
                Transform::default(),
                Pickable::IGNORE,
                bevy::light::NotShadowCaster,
            ));
            // The opaque batch keeps frustum culling: fading only moves
            // buildings out of it, so its first bounds stay valid. Culling
            // matters most for the shadow cascades, which otherwise draw
            // the whole city three times a frame.
            commands.entity(entity).insert((
                bounds,
                CullableCityBatch,
                RouteBuildings::new(baked, colors, handle.clone(), faded.clone()),
            ));
            handles.push(faded);
        }
        handles.push(handle);
    }
    for mesh in forest::meshes(&city.trees, season, &city.colors.trees) {
        let bounds = mesh.get_aabb().expect("forest stand has vertices");
        let handle = meshes.add(mesh);
        commands.spawn((
            CityTerrain,
            CullableCityBatch,
            bounds,
            Mesh3d(handle.clone()),
            MeshMaterial3d(building_material.clone()),
            Transform::default(),
            Pickable::IGNORE,
        ));
        handles.push(handle);
    }
    view.meshes = handles;
    view.terrain_material = Some(ground_material);
    view.surface = Some(surface);
    view.materials = vec![building_material, faded_material];
    view.materials.extend(road_material);
    view.image = Some(image);
    view.loaded = Some(key);
    view.revision += 1;
}

/// Partition whole triangles. Shared tile edges retain identical positions,
/// normals and city-wide UVs because all attributes come from the baked mesh.
fn ground_tiles(mesh: GroundMesh) -> Vec<GroundMesh> {
    const TILE_SIZE: f32 = 512.;
    let mut tiles: BTreeMap<_, Vec<u32>> = BTreeMap::new();
    for triangle in mesh.indices.chunks_exact(3) {
        let centre = triangle
            .iter()
            .map(|&index| Vec3::from_array(mesh.positions[index as usize]).truncate())
            .sum::<Vec2>()
            / 3.;
        let tile = (centre / TILE_SIZE).floor().as_ivec2();
        tiles
            .entry((tile.x, tile.y))
            .or_default()
            .extend_from_slice(triangle);
    }
    if tiles.len() <= 1 {
        return vec![mesh];
    }
    // Reuse a dense index lookup and reset only the vertices touched by this tile.
    let mut remap = vec![u32::MAX; mesh.positions.len()];
    let mut touched = Vec::new();
    tiles
        .into_values()
        .map(|indices| {
            let mut tile = GroundMesh {
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                indices: Vec::with_capacity(indices.len()),
            };
            for index in indices {
                let source = index as usize;
                let local = &mut remap[source];
                if *local == u32::MAX {
                    *local = tile.positions.len() as u32;
                    tile.positions.push(mesh.positions[source]);
                    tile.normals.push(mesh.normals[source]);
                    tile.uvs.push(mesh.uvs[source]);
                    touched.push(source);
                }
                tile.indices.push(*local);
            }
            for source in touched.drain(..) {
                remap[source] = u32::MAX;
            }
            tile
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_tiles_keep_indexed_triangles_and_attributes_across_seams() {
        let mesh = GroundMesh {
            positions: vec![
                [500., 0., 1.],
                [520., 0., 2.],
                [500., 50., 3.],
                [520., 50., 4.],
            ],
            normals: vec![[0., 0., 1.], [0.1, 0., 1.], [0.2, 0., 1.], [0.3, 0., 1.]],
            uvs: vec![[0., 0.], [1., 0.], [0., 1.], [1., 1.]],
            indices: vec![0, 1, 2, 1, 3, 2],
        };
        let vertices = |mesh: &GroundMesh| {
            mesh.indices
                .iter()
                .map(|&index| {
                    let index = index as usize;
                    (mesh.positions[index], mesh.normals[index], mesh.uvs[index])
                })
                .collect::<Vec<_>>()
        };
        let expected = vertices(&mesh);
        let tiles = ground_tiles(mesh);
        assert_eq!(tiles.len(), 2);
        assert_eq!(
            tiles.iter().flat_map(vertices).collect::<Vec<_>>(),
            expected
        );
    }
}
