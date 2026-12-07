//! Raised board-game pawns and stop-sign totems. Dimensions are in screen pixels.
//!
//! `Sign` symbols come from [`MarkerSymbols`], which the host may replace
//! before the plugin's startup; an unlisted symbol shows as `?`.
use crate::{MapRole, marker_icons, marker_mesh};
use bevy::prelude::*;
use std::collections::BTreeMap;
/// The colour of the player's piece, its ring and its route.
pub const PLAYER_COLOR: Color = Color::srgb(0.2, 0.95, 0.95);

/// The ring under the player's piece, for the host to animate.
#[derive(Component)]
pub struct PlayerPulse;

/// The symbols signs can carry. Each is one or two characters of the bundled
/// font (DejaVu Sans Bold), drawn once into a texture at startup.
#[derive(Resource, Clone)]
pub struct MarkerSymbols(pub Vec<&'static str>);

impl Default for MarkerSymbols {
    fn default() -> Self {
        MarkerSymbols(marker_icons::SYMBOLS.to_vec())
    }
}

#[derive(Resource)]
pub struct MarkerAssets {
    cylinder: Handle<Mesh>,
    sphere: Handle<Mesh>,
    cone: Handle<Mesh>,
    cube: Handle<Mesh>,
    diamond: Handle<Mesh>,
    ring: Handle<Mesh>,
    roof: Handle<Mesh>,
    icons: BTreeMap<&'static str, Handle<StandardMaterial>>,
    colors: BTreeMap<[u32; 4], Handle<StandardMaterial>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerPiece {
    /// A pawn with a round head and a pulsing ring: the player's piece.
    Player,
    /// A pawn with a pointed head: something hostile.
    SpikedPawn,
    /// A pawn with a faceted head: an enforcer or guard.
    DiamondPawn,
    /// A pawn wearing a top hat: a dignitary.
    HattedPawn,
    /// A flag on a pole: where to go.
    Flag,
    /// A little house.
    House,
    /// A post carrying a square sign with one of the icon symbols.
    Sign(&'static str),
}
pub fn marker_size(role: MapRole) -> f32 {
    match role {
        MapRole::Player => 1.12,
        MapRole::Selected | MapRole::Threat => 1.,
        MapRole::Goal | MapRole::Home => 0.95,
        MapRole::Street | MapRole::Notice => 0.65,
        _ => 0.82,
    }
}
pub fn setup_markers(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    symbols: Option<Res<MarkerSymbols>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // The house door and the unknown sign are always available.
    let mut symbols = symbols.map(|s| s.0.clone()).unwrap_or_default();
    symbols.extend(["?", "⌂"]);
    let icons = symbols
        .into_iter()
        .map(|s| {
            let image = images.add(marker_icons::icon(s));
            (
                s,
                materials.add(StandardMaterial {
                    base_color_texture: Some(image),
                    perceptual_roughness: 0.5,
                    emissive: LinearRgba::rgb(0.12, 0.12, 0.12),
                    ..default()
                }),
            )
        })
        .collect();
    commands.insert_resource(MarkerAssets {
        cylinder: meshes.add(Cylinder::new(1., 1.)),
        sphere: meshes.add(Sphere::new(1.).mesh().uv(20, 12)),
        cone: meshes.add(Cone::new(1., 1.)),
        cube: meshes.add(Cuboid::new(1., 1., 1.)),
        diamond: meshes.add(marker_mesh::diamond()),
        ring: meshes.add(Torus::new(0.88, 1.)),
        roof: meshes.add(marker_mesh::house_roof()),
        icons,
        colors: BTreeMap::new(),
    });
}
impl MarkerAssets {
    fn color(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        color: Color,
    ) -> Handle<StandardMaterial> {
        let c = color.to_linear();
        let key = [
            c.red.to_bits(),
            c.green.to_bits(),
            c.blue.to_bits(),
            c.alpha.to_bits(),
        ];
        self.colors
            .entry(key)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: color,
                    perceptual_roughness: 0.36,
                    metallic: 0.08,
                    emissive: LinearRgba::rgb(c.red * 0.12, c.green * 0.12, c.blue * 0.12),
                    ..default()
                })
            })
            .clone()
    }
    pub fn spawn(
        &mut self,
        parent: &mut ChildSpawnerCommands,
        materials: &mut Assets<StandardMaterial>,
        piece: MarkerPiece,
        fill: Color,
        accent: Color,
        offset: Vec3,
    ) {
        let body = self.color(materials, fill);
        let base = self.color(materials, accent);
        let dark = self.color(materials, Color::srgb(0.025, 0.045, 0.06));
        let stand = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        parent
            .spawn((
                Transform::from_translation(offset),
                Visibility::Inherited,
                Pickable::IGNORE,
            ))
            .with_children(|p| {
                let part = |p: &mut ChildSpawnerCommands,
                            mesh: Handle<Mesh>,
                            material: Handle<StandardMaterial>,
                            position: Vec3,
                            size: Vec3,
                            rotation: Quat| {
                    p.spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::from_translation(position)
                            .with_scale(size)
                            .with_rotation(rotation),
                        Pickable::IGNORE,
                        // Pieces keep a constant screen size, so far away
                        // they are huge and their shadows would cover blocks.
                        bevy::light::NotShadowCaster,
                    ));
                };
                part(
                    p,
                    self.cylinder.clone(),
                    dark.clone(),
                    Vec3::Z * 1.5,
                    Vec3::new(16., 3., 16.),
                    stand,
                );
                part(
                    p,
                    self.cylinder.clone(),
                    base.clone(),
                    Vec3::Z * 3.5,
                    Vec3::new(14., 3., 14.),
                    stand,
                );
                match piece {
                    MarkerPiece::Player
                    | MarkerPiece::SpikedPawn
                    | MarkerPiece::DiamondPawn
                    | MarkerPiece::HattedPawn => {
                        part(
                            p,
                            self.cone.clone(),
                            body.clone(),
                            Vec3::Z * 17.,
                            Vec3::new(10., 23., 10.),
                            stand,
                        );
                        part(
                            p,
                            self.cylinder.clone(),
                            body.clone(),
                            Vec3::Z * 27.,
                            Vec3::new(7., 4., 7.),
                            stand,
                        );
                        if piece == MarkerPiece::SpikedPawn {
                            part(
                                p,
                                self.cone.clone(),
                                body,
                                Vec3::Z * 35.,
                                Vec3::new(9., 15., 9.),
                                stand,
                            );
                        } else {
                            part(
                                p,
                                if piece == MarkerPiece::DiamondPawn {
                                    self.diamond.clone()
                                } else {
                                    self.sphere.clone()
                                },
                                body,
                                Vec3::Z * 36.,
                                Vec3::splat(8.),
                                Quat::IDENTITY,
                            );
                        }
                        if piece == MarkerPiece::HattedPawn {
                            part(
                                p,
                                self.cylinder.clone(),
                                dark.clone(),
                                Vec3::Z * 43.,
                                Vec3::new(11., 2., 11.),
                                stand,
                            );
                            part(
                                p,
                                self.cylinder.clone(),
                                dark,
                                Vec3::Z * 47.,
                                Vec3::new(7., 7., 7.),
                                stand,
                            );
                        }
                    }
                    MarkerPiece::House => {
                        part(
                            p,
                            self.cube.clone(),
                            body.clone(),
                            Vec3::Z * 15.,
                            Vec3::new(21., 20., 20.),
                            Quat::IDENTITY,
                        );
                        part(
                            p,
                            self.roof.clone(),
                            body,
                            Vec3::Z * 25.,
                            Vec3::ONE,
                            Quat::IDENTITY,
                        );
                        part(
                            p,
                            self.cube.clone(),
                            self.icons["⌂"].clone(),
                            Vec3::new(0., -10.1, 15.),
                            Vec3::new(13., 13., 0.6),
                            stand,
                        );
                    }
                    MarkerPiece::Flag => {
                        part(
                            p,
                            self.cylinder.clone(),
                            dark,
                            Vec3::Z * 23.,
                            Vec3::new(2.5, 38., 2.5),
                            stand,
                        );
                        part(
                            p,
                            self.cube.clone(),
                            base,
                            Vec3::new(9., 0., 34.),
                            Vec3::new(22., 4., 17.),
                            Quat::IDENTITY,
                        );
                        part(
                            p,
                            self.sphere.clone(),
                            body,
                            Vec3::Z * 43.,
                            Vec3::splat(3.5),
                            Quat::IDENTITY,
                        );
                    }
                    MarkerPiece::Sign(symbol) => {
                        part(
                            p,
                            self.cylinder.clone(),
                            body,
                            Vec3::Z * 15.,
                            Vec3::new(2.8, 23., 2.8),
                            stand,
                        );
                        part(
                            p,
                            self.cube.clone(),
                            self.icons.get(symbol).unwrap_or(&self.icons["?"]).clone(),
                            Vec3::Z * 32.,
                            Vec3::splat(32.),
                            stand,
                        );
                    }
                }
                if piece == MarkerPiece::Player {
                    p.spawn((
                        PlayerPulse,
                        Mesh3d(self.ring.clone()),
                        MeshMaterial3d(self.color(materials, PLAYER_COLOR)),
                        Transform::from_translation(Vec3::Z * 2.)
                            .with_rotation(stand)
                            .with_scale(Vec3::splat(24.)),
                        Pickable::IGNORE,
                        bevy::light::NotShadowCaster,
                    ));
                }
            });
    }
}
/// The same projected 3D volume is used for hover and clicks, including the post.
pub fn marker_hit_rect(
    camera: &Camera,
    tf: &GlobalTransform,
    anchor: Vec3,
    role: MapRole,
    extra: bool,
) -> Option<Rect> {
    let point = camera.world_to_viewport(tf, anchor).ok()?;
    let unit = camera.world_to_viewport(tf, anchor + Vec3::X).ok()?;
    let scale = marker_size(role) / point.distance(unit).max(0.001);
    let mut lo = Vec2::splat(f32::INFINITY);
    let mut hi = Vec2::splat(f32::NEG_INFINITY);
    let radius = if role == MapRole::Player { 28. } else { 18. };
    for x in [if extra { -64. } else { -radius }, radius] {
        for y in [-radius, radius] {
            for z in [0., 52.] {
                let p = camera
                    .world_to_viewport(tf, anchor + Vec3::new(x, y, z) * scale)
                    .ok()?;
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
    }
    let centre = (lo + hi) * 0.5;
    let half = ((hi - lo) * 0.5 + Vec2::splat(5.)).max(Vec2::splat(22.));
    Some(Rect::from_corners(centre - half, centre + half))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_ZOOM, MIN_ZOOM};
    use bevy::camera::CameraProjection;
    #[test]
    fn raised_caps_and_companion_threats_remain_clickable_at_every_zoom_and_tilt() {
        for zoom in [MIN_ZOOM, 1., MAX_ZOOM] {
            for tilt in [0.0_f32, 0.45, 0.85] {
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
                let distance = 960. * zoom / (2. * 30.0_f32.to_radians().tan());
                let anchor = Vec3::new(0., 0., 80.);
                let transform = GlobalTransform::from(
                    Transform::from_translation(
                        anchor + Vec3::new(0., -tilt.sin(), tilt.cos()) * distance,
                    )
                    .looking_at(anchor, Vec3::Y),
                );
                for role in [
                    MapRole::Player,
                    MapRole::Selected,
                    MapRole::Place,
                    MapRole::Landmark,
                ] {
                    let rect = marker_hit_rect(&camera, &transform, anchor, role, true).unwrap();
                    assert!(rect.width() >= 44. && rect.height() >= 44.);
                    let point = camera.world_to_viewport(&transform, anchor).unwrap();
                    let unit = camera
                        .world_to_viewport(&transform, anchor + Vec3::X)
                        .unwrap();
                    let scale = marker_size(role) / point.distance(unit);
                    for local in [Vec3::ZERO, Vec3::Z * 44., Vec3::new(-45., 0., 42.)] {
                        let screen = camera
                            .world_to_viewport(&transform, anchor + local * scale)
                            .unwrap();
                        assert!(
                            rect.contains(screen),
                            "{zoom}/{tilt}/{role:?}: {screen:?} outside {rect:?}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod symbol_tests {
    use super::*;

    #[test]
    fn hosts_choose_the_sign_symbols_and_unlisted_ones_fall_back() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(MarkerSymbols(vec!["A", "Z"]))
            .add_systems(Startup, setup_markers);
        app.update();
        let assets = app.world().resource::<MarkerAssets>();
        let mut symbols: Vec<_> = assets.icons.keys().copied().collect();
        symbols.sort();
        assert_eq!(symbols, ["?", "A", "Z", "⌂"]);
        let unknown = assets.icons.get("€").unwrap_or(&assets.icons["?"]);
        assert_eq!(unknown, &assets.icons["?"]);
    }
}
