//! Warm facade lights, batched with the buildings that carry them.
use super::building_fade::RouteBuildings;
use super::restoration::{RepairMask, SurfaceMaterial};
use super::{CityTerrain, MapLighting};
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use tmz_terrain::baked::{BakedMesh, WINDOW_PALETTE};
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
    mut materials: ResMut<Assets<SurfaceMaterial>>,
    mask: Res<RepairMask>,
    mut material: Local<Option<Handle<SurfaceMaterial>>>,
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
                materials.add(SurfaceMaterial {
                    base: StandardMaterial {
                        unlit: true,
                        base_color: Color::srgb(1., 0.75, 0.35),
                        ..default()
                    },
                    extension: mask.extension(),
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
        let range = start as usize..end as usize;
        if buildings.palette[range.clone()].contains(&WINDOW_PALETTE) {
            lit_panes(buildings, range, &mut positions, &mut normals, &mut indices);
            continue;
        }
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

/// Baked window panes, about half of them lit, a hair in front of the glass.
fn lit_panes(
    buildings: &BakedMesh,
    range: std::ops::Range<usize>,
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    indices: &mut Vec<u32>,
) {
    // Panes are quads: two triangles in a row with the window palette.
    let mut i = range.start;
    while i + 6 <= range.end {
        if buildings.palette[i] != WINDOW_PALETTE {
            i += 3;
            continue;
        }
        let quad = &buildings.positions[i..i + 6];
        i += 6;
        let centre = quad.iter().fold(Vec3::ZERO, |sum, p| sum + Vec3::from(*p)) / 6.0;
        let bits = (centre * 8.0).as_ivec3();
        let hash = (bits.x as u32).wrapping_mul(0x9E37_79B1)
            ^ (bits.y as u32).wrapping_mul(0x85EB_CA77)
            ^ (bits.z as u32).wrapping_mul(0xC2B2_AE3D);
        if hash.wrapping_mul(0x2545_F491) >> 28 >= 12 {
            continue;
        }
        let normal = Vec3::from(buildings.normals[i - 6]);
        // Small panes glow a little wider, or they vanish at map distance.
        let width = quad.iter().map(|p| (Vec3::from(*p) - centre).length()).fold(0.0, f32::max);
        let grow = if width < 2.0 { 1.7 } else { 1.0 };
        let first = positions.len() as u32;
        for p in quad {
            let p = centre + (Vec3::from(*p) - centre) * grow;
            positions.push((p + normal * 0.04).to_array());
            normals.push(normal.to_array());
        }
        indices.extend(first..first + 6);
    }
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
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<SurfaceMaterial>>()
            .init_resource::<RepairMask>()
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
