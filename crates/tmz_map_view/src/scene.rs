//! The places on the map, as the host describes them.
//!
//! The host fills [`MapScene`] (and bumps `revision`); [`sync_map_scene`]
//! keeps one retained entity group per place and respawns only the places
//! whose description changed. [`project_map_labels`] then lays the labels
//! out on screen around whatever the host lists in [`LabelObstacles`].

use crate::{
    CameraControl, CityCamera, LabelCandidate, MapMarker, MapRole, MarkerArt, MarkerAssets,
    MarkerPiece, MovingPlayerMarker, TravelMotion, piece_hit_rect, place_labels,
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct SceneLabel {
    /// Unique within its place (`"name"`, `"tag-0"`...).
    pub key: String,
    pub text: String,
    pub size: f32,
    pub color: Color,
    /// Decides priority and at which zoom the label shows.
    pub role: MapRole,
    /// Preferred distance below the place, in screen pixels.
    pub offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScenePlace {
    pub id: String,
    /// Where the piece stands, in world units.
    pub position: Vec3,
    pub role: MapRole,
    pub piece: MarkerPiece,
    pub fill: Color,
    pub accent: Color,
    /// The piece follows [`TravelMotion`] instead of standing still.
    pub travels: bool,
    /// A second piece standing next to the first (whoever is met here).
    pub companion: Option<(MarkerPiece, Color)>,
    pub labels: Vec<SceneLabel>,
}

#[derive(Resource, Default)]
pub struct MapScene {
    /// Everything is despawned when this changes (another map).
    pub key: String,
    pub font: Handle<Font>,
    pub places: Vec<ScenePlace>,
    /// Bump after changing `places`.
    pub revision: u64,
}

impl MapScene {
    /// The place whose piece is under the screen position `p`, if any. Uses
    /// the same projected volume as the marker, so what is drawn is what is
    /// clickable; pieces hidden at this `zoom` cannot be picked.
    pub fn pick(&self, p: Vec2, zoom: f32, camera: &Camera, tf: &GlobalTransform) -> Option<&str> {
        self.places
            .iter()
            .filter(|place| place.role.marker_visible(zoom))
            .filter_map(|place| {
                let rect = piece_hit_rect(
                    camera,
                    tf,
                    place.position,
                    place.role,
                    place.piece,
                    place.companion.is_some(),
                )?;
                rect.contains(p)
                    .then_some((rect.center().distance(p), place.id.as_str()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

/// Parent of every place on the map.
#[derive(Component)]
pub struct MapRoot;

/// A screen-readable label with explicit importance, independent of its text.
/// The host may add its own components to new labels (`Added<MapLabel>`); the
/// text is the label's only child.
#[derive(Component)]
pub struct MapLabel {
    /// `"<place id>:<label key>"`.
    pub id: String,
    /// The place this label belongs to.
    pub owner: String,
    at: Vec3,
    offset: f32,
    role: MapRole,
    fallback_size: Vec2,
    previous: Option<Vec2>,
}

/// The retained entities: place id -> (description, entity).
#[derive(Resource, Default)]
pub struct MapEntityCache {
    key: Option<String>,
    revision: Option<u64>,
    root: Option<Entity>,
    pub nodes: BTreeMap<String, (String, Entity)>,
}

pub fn sync_map_scene(
    mut commands: Commands,
    scene: Res<MapScene>,
    assets: Option<ResMut<MarkerAssets>>,
    art: Res<MarkerArt>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    roots: Query<Entity, With<MapRoot>>,
    mut cache: ResMut<MapEntityCache>,
) {
    let Some(mut assets) = assets else {
        return;
    };
    if cache.revision == Some(scene.revision) && !art.is_changed() {
        return;
    }
    cache.revision = Some(scene.revision);
    if art.is_changed() {
        // Art may have changed under an unchanged description: respawn.
        for (signature, _) in cache.nodes.values_mut() {
            signature.clear();
        }
    }
    if cache.key.as_ref() != Some(&scene.key) {
        for r in &roots {
            commands.entity(r).despawn();
        }
        cache.nodes.clear();
        cache.root = None;
        cache.key = Some(scene.key.clone());
    }
    let root_entity = if let Some(entity) = cache.root {
        entity
    } else {
        let entity = commands
            .spawn((
                MapRoot,
                Transform::default(),
                Visibility::default(),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.),
                    height: Val::Percent(100.),
                    ..default()
                },
                GlobalZIndex(-1),
                Pickable::IGNORE,
            ))
            .id();
        cache.root = Some(entity);
        entity
    };
    let mut retained = BTreeSet::new();
    commands.entity(root_entity).with_children(|root| {
        for place in &scene.places {
            retained.insert(place.id.clone());
            let signature = format!("{place:?}");
            if cache
                .nodes
                .get(&place.id)
                .is_some_and(|(old, _)| old == &signature)
            {
                continue;
            }
            if let Some((_, entity)) = cache.nodes.remove(&place.id) {
                root.commands().entity(entity).despawn();
            }
            let mut group = root.spawn((
                Transform::default(),
                Visibility::Inherited,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.),
                    height: Val::Percent(100.),
                    ..default()
                },
                Pickable::IGNORE,
            ));
            cache
                .nodes
                .insert(place.id.clone(), (signature, group.id()));
            group.with_children(|root| {
                let role = place.role;
                let mut marker = root.spawn((
                    MapMarker { role },
                    Transform::from_translation(place.position),
                    Visibility::default(),
                    Pickable::IGNORE,
                ));
                if place.travels {
                    marker.insert(MovingPlayerMarker);
                }
                marker.with_children(|marker| {
                    assets.spawn(
                        marker,
                        &mut materials,
                        &art,
                        place.piece,
                        place.fill,
                        place.accent,
                        Vec3::ZERO,
                    );
                });
                if let Some((piece, color)) = place.companion {
                    root.spawn((
                        MapMarker { role },
                        Transform::from_translation(place.position),
                        Visibility::default(),
                        Pickable::IGNORE,
                    ))
                    .with_children(|marker| {
                        assets.spawn(
                            marker,
                            &mut materials,
                            &art,
                            piece,
                            color,
                            Color::srgb(0.95, 0.95, 0.95),
                            Vec3::NEG_X * 45.,
                        );
                    });
                }
                for label in &place.labels {
                    // Until the text is measured, estimate from its length.
                    let width =
                        (label.text.chars().count() as f32 * label.size * 0.65 + 10.).min(320.);
                    root.spawn((
                        MapLabel {
                            id: format!("{}:{}", place.id, label.key),
                            owner: place.id.clone(),
                            at: place.position + Vec3::Z * 2.,
                            offset: label.offset,
                            role: label.role,
                            fallback_size: Vec2::new(width, label.size * 1.3 + 4.),
                            previous: None,
                        },
                        Node {
                            position_type: PositionType::Absolute,
                            max_width: Val::Px(320.),
                            padding: UiRect::axes(Val::Px(5.), Val::Px(2.)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0., 0., 0., 0.72)),
                        children![(
                            Text::new(label.text.clone()),
                            TextFont::from_font_size(label.size).with_font(scene.font.clone()),
                            TextColor(label.color),
                            Pickable::IGNORE
                        )],
                    ));
                }
            });
        }
    });
    let removed: Vec<_> = cache
        .nodes
        .keys()
        .filter(|id| !retained.contains(*id))
        .cloned()
        .collect();
    for id in removed {
        if let Some((_, entity)) = cache.nodes.remove(&id) {
            commands.entity(entity).despawn();
        }
    }
}

/// Screen space the labels must stay inside and keep clear of. The host
/// refreshes it before [`project_map_labels`].
#[derive(Resource, Default)]
pub struct LabelObstacles {
    /// Where labels may go, in logical pixels. Left empty, labels use the
    /// whole camera viewport.
    pub viewport: Rect,
    pub reserved: Vec<Rect>,
}

#[allow(clippy::type_complexity)]
pub fn project_map_labels(
    motion: Option<Res<TravelMotion>>,
    cam: Res<CameraControl>,
    obstacles: Res<LabelObstacles>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
    mut labels: Query<
        (
            Entity,
            &mut MapLabel,
            &mut Node,
            &mut Visibility,
            &ComputedNode,
        ),
        Without<MapMarker>,
    >,
    mut gizmos: Gizmos,
) {
    let (camera, transform) = *camera;
    let mut candidates = Vec::new();
    for (_, mut label, _, _, measured) in &mut labels {
        if label.role == MapRole::Player
            && let Some(position) = motion.as_ref().and_then(|m| m.position)
        {
            label.at = position + Vec3::Z * 2.;
        }
        if !label.role.label_visible(cam.zoom) {
            continue;
        }
        if let Ok(point) = camera.world_to_viewport(transform, label.at) {
            let size = if measured.is_empty() {
                label.fallback_size
            } else {
                measured.size() * measured.inverse_scale_factor()
            };
            candidates.push(LabelCandidate {
                id: label.id.clone(),
                anchor: point,
                size,
                preferred: Vec2::new(12., label.offset),
                previous: label.previous,
                role: label.role,
            });
        }
    }
    let viewport = if obstacles.viewport.is_empty() {
        camera.logical_viewport_rect().unwrap_or_default()
    } else {
        obstacles.viewport
    };
    let placed: BTreeMap<_, _> = place_labels(candidates, viewport, &obstacles.reserved)
        .into_iter()
        .map(|label| (label.id, label.rect))
        .collect();
    for (_, mut label, mut node, mut visibility, _) in &mut labels {
        if let Some(rect) = placed.get(&label.id) {
            node.left = Val::Px(rect.min.x);
            node.top = Val::Px(rect.min.y);
            *visibility = Visibility::Inherited;
            if let Ok(anchor) = camera.world_to_viewport(transform, label.at) {
                label.previous = Some(rect.min - anchor);
                let end = anchor.clamp(rect.min, rect.max);
                if anchor.distance(end) > 12.
                    && let Ok(ray) = camera.viewport_to_world(transform, end)
                    && let Some(distance) =
                        ray.intersect_plane(Vec3::Z * label.at.z, InfinitePlane3d::new(Vec3::Z))
                {
                    gizmos.line(
                        label.at,
                        ray.get_point(distance),
                        Color::srgba(0.8, 0.86, 0.9, 0.4),
                    );
                }
            }
        } else {
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_ZOOM;
    use bevy::camera::CameraProjection;

    fn place(id: &str, x: f32, role: MapRole) -> ScenePlace {
        ScenePlace {
            id: id.into(),
            position: Vec3::new(x, 0., 80.),
            role,
            piece: MarkerPiece::Flag,
            fill: Color::WHITE,
            accent: Color::WHITE,
            travels: false,
            companion: None,
            labels: vec![],
        }
    }

    #[test]
    fn picking_finds_the_piece_under_the_cursor_and_ignores_hidden_ones() {
        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(1600, 960),
            scale_factor: 1.,
        });
        camera.computed.clip_from_view = PerspectiveProjection {
            fov: 60.0_f32.to_radians(),
            aspect_ratio: 1600. / 960.,
            ..default()
        }
        .get_clip_from_view();
        let focus = Vec3::new(0., 0., 80.);
        let tf = GlobalTransform::from(
            Transform::from_translation(focus + Vec3::Z * 800.).looking_at(focus, Vec3::Y),
        );
        let scene = MapScene {
            places: vec![
                place("goal", -200., MapRole::Goal),
                place("shop", 200., MapRole::Place),
            ],
            ..default()
        };
        let at = |x: f32| {
            camera
                .world_to_viewport(&tf, Vec3::new(x, 0., 80.))
                .unwrap()
        };
        assert_eq!(scene.pick(at(-200.), 1., &camera, &tf), Some("goal"));
        assert_eq!(scene.pick(at(200.), 1., &camera, &tf), Some("shop"));
        assert_eq!(scene.pick(at(0.), 1., &camera, &tf), None);
        // Ordinary places are not drawn in the overview, so they cannot be clicked.
        assert_eq!(scene.pick(at(200.), MAX_ZOOM, &camera, &tf), None);
        assert_eq!(scene.pick(at(-200.), MAX_ZOOM, &camera, &tf), Some("goal"));
    }
}
