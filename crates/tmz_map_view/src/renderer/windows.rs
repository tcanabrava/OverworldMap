//! Warm facade lights, batched with the buildings that carry them.
use super::building_fade::RouteBuildings;
use super::{CityTerrain, MapLighting};
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use tmz_terrain::baked::BakedMesh;
use std::time::{Duration, Instant};

#[derive(Component)]
pub(crate) struct LitWindows;

#[derive(Component)]
pub(crate) struct WindowsPrepared;

/// Keep the first evening responsive by preparing a few batches per frame.
const PREPARATION_BUDGET: Duration = Duration::from_millis(2);

pub(crate) fn prepare(
    mut commands: Commands,
    lighting: Res<MapLighting>,
    batches: Query<(Entity, &RouteBuildings), Without<WindowsPrepared>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut material: Local<Option<Handle<StandardMaterial>>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !lighting.city_lights || batches.is_empty() {
        return;
    }
    let start = Instant::now();
    let mut batches = batches.iter().peekable();
    while let Some((entity, batch)) = batches.next() {
        commands.entity(entity).insert(WindowsPrepared);
        if let Some(mesh) = mesh(&batch.baked) {
            let material = material.get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    unlit: true,
                    base_color: Color::srgb(1., 0.75, 0.35),
                    ..default()
                })
            });
            commands.spawn((
                CityTerrain,
                LitWindows,
                ChildOf(entity),
                Visibility::Hidden,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Pickable::IGNORE,
                bevy::light::NotShadowCaster,
            ));
        }
        if start.elapsed() >= PREPARATION_BUDGET && batches.peek().is_some() {
            redraw.write(RequestRedraw);
            break;
        }
    }
}

fn mesh(buildings: &BakedMesh) -> Option<Mesh> {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    for &(start, end) in &buildings.buildings {
        let mut walls: [Option<(f32, Vec3, Vec3, Vec3, Vec3)>; 4] = [None; 4];
        let range = start as usize..end as usize;
        let triangles = buildings.positions[range.clone()].chunks_exact(3);
        let face_normals = buildings.normals[range].iter().step_by(3);
        for (triangle, &normal) in triangles.zip(face_normals) {
            let normal = Vec3::from(normal);
            if normal.z.abs() > 0.05 || normal.truncate().length_squared() < 0.9 {
                continue;
            }
            let [a, b, c] = std::array::from_fn(|j| Vec3::from(triangle[j]));
            let area = (b - a).cross(c - a).length();
            let axis = if normal.x.abs() > normal.y.abs() {
                0
            } else {
                1
            };
            let side = axis * 2 + usize::from(normal[axis] < 0.);
            if walls[side].is_none_or(|(best, ..)| area > best) {
                walls[side] = Some((area, a, b, c, normal));
            }
        }
        for (area, a, b, c, normal) in walls.into_iter().flatten() {
            let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
            // Keep the pane inside the triangle, even on narrow wall fragments.
            let radius = (area / (longest.max(f32::EPSILON) * 3.) * 0.68).min(3.0);
            if radius < 0.65 {
                continue;
            }
            let centre = (a + b + c) / 3. + normal * 0.08;
            let right = Vec3::Z.cross(normal).normalize() * radius;
            let up = Vec3::Z * radius * 0.72;
            let [bl, br, tr, tl] = [
                centre - right - up,
                centre + right - up,
                centre + right + up,
                centre - right + up,
            ];
            let first = positions.len() as u32;
            positions.extend([bl, br, tr, tl].map(|vertex| vertex.to_array()));
            normals.extend([normal.to_array(); 4]);
            indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        }
    }
    if positions.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_indices(bevy::mesh::Indices::U32(indices));
    Some(mesh)
}

pub(crate) fn update_visibility(
    lighting: Res<MapLighting>,
    batches: Query<Ref<RouteBuildings>>,
    mut windows: Query<(&ChildOf, &mut Visibility, Ref<LitWindows>)>,
) {
    if !lighting.city_lights && !lighting.is_changed() {
        return;
    }
    for (parent, mut visibility, windows) in &mut windows {
        let Ok(batch) = batches.get(parent.parent()) else {
            continue;
        };
        if lighting.is_changed() || windows.is_added() || batch.is_changed() {
            // Illuminated panes should disappear with walls cleared for a route.
            let visible = lighting.city_lights && !batch.mask.contains(&true);
            visibility.set_if_neq(if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_created_on_demand_and_follow_their_building_batch() {
        let mut app = App::new();
        app.init_resource::<MapLighting>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_message::<RequestRedraw>()
            .add_systems(Update, (prepare, update_visibility).chain());
        let world = app.world_mut();
        let parent = world
            .spawn(RouteBuildings::new(
                BakedMesh {
                    indices: vec![],
                    buildings: vec![(0, 3)],
                    positions: vec![[0., 0., 0.], [24., 0., 0.], [0., 0., 24.]],
                    normals: vec![[0., -1., 0.]; 3],
                    palette: vec![0; 3],
                },
                vec![[1.; 4]; 3],
                default(),
                default(),
            ))
            .id();

        app.update();
        assert!(app.world().get::<WindowsPrepared>(parent).is_none());
        assert!(app.world().resource::<Assets<Mesh>>().is_empty());

        app.world_mut().resource_mut::<MapLighting>().city_lights = true;
        app.update();
        let window = app.world().get::<Children>(parent).unwrap()[0];
        assert_eq!(
            app.world().get::<Visibility>(window),
            Some(&Visibility::Inherited)
        );
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 1);

        app.world_mut()
            .get_mut::<RouteBuildings>(parent)
            .unwrap()
            .mask[0] = true;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(window),
            Some(&Visibility::Hidden)
        );

        app.world_mut().resource_mut::<MapLighting>().city_lights = false;
        app.update();
        app.world_mut()
            .get_mut::<RouteBuildings>(parent)
            .unwrap()
            .mask[0] = false;
        app.world_mut().resource_mut::<MapLighting>().city_lights = true;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(window),
            Some(&Visibility::Inherited)
        );
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 1);

        app.world_mut().despawn(parent);
        assert!(app.world().get_entity(window).is_err());
    }
}
