//! Raised board-game pawns and stop-sign totems. Dimensions are in screen pixels.
//!
//! `Sign` symbols come from [`MarkerSymbols`], which the host may replace
//! before the plugin's startup; an unlisted symbol shows as `?`.
//!
//! Games draw their own pieces by registering pictures or models in
//! [`MarkerArt`] and using the [`CustomPiece`] it returns as
//! [`MarkerPiece::Custom`].
use crate::{CityCamera, MapRole, marker_icons, marker_mesh};
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};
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
    quad: Handle<Mesh>,
    icons: BTreeMap<&'static str, Handle<StandardMaterial>>,
    colors: BTreeMap<[u32; 4], Handle<StandardMaterial>>,
    /// Picture materials by (image, tint).
    pictures: HashMap<(AssetId<Image>, [u32; 4]), Handle<StandardMaterial>>,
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
    /// The game's own picture or model, from [`MarkerArt`]. Shows as a `?`
    /// sign if the art is gone.
    Custom(CustomPiece),
}

impl MarkerPiece {
    /// Half the width and the height of the piece, in piece units, for
    /// clicks.
    fn extent(self) -> (f32, f32) {
        match self {
            MarkerPiece::Custom(piece) => (piece.half_width as f32, piece.top as f32),
            _ => (18., 52.),
        }
    }
}

/// What a custom piece looks like.
#[derive(Clone, Debug)]
pub enum PieceLook {
    /// A picture standing on the base and turned to the camera, like a
    /// cardboard standee. `size` is its width and height in piece units: the
    /// built-in pawns are about 16 wide and 44 tall, and pieces keep their
    /// size on screen (one piece unit is about one pixel at
    /// [`marker_size`] 1). Transparent pixels show the map through.
    Picture { image: Handle<Image>, size: Vec2 },
    /// A 3D model (a glTF scene, say) standing on the base, placed by
    /// `transform` in piece units with z up. glTF models are y-up: turn them
    /// with `Quat::from_rotation_x(FRAC_PI_2)`. `height` is how tall the
    /// model ends up, for clicks.
    Model { scene: Handle<WorldAsset>, transform: Transform, height: f32 },
}

/// A custom piece: a look and how it stands. Register it in [`MarkerArt`].
#[derive(Clone, Debug)]
pub struct PieceArt {
    pub look: PieceLook,
    /// Multiply a picture by the place's `fill`, to colour one white figure
    /// differently for each side.
    pub tint: bool,
    /// Stand it on the round base in the place's `accent` colour.
    pub base: bool,
    /// The player's pulsing ring under it.
    pub ring: bool,
}

impl PieceArt {
    /// A picture `size` piece units wide and tall, on the round base.
    pub fn picture(image: Handle<Image>, size: Vec2) -> Self {
        PieceArt { look: PieceLook::Picture { image, size }, tint: false, base: true, ring: false }
    }

    /// A model placed by `transform` and `height` units tall, on the round
    /// base.
    pub fn model(scene: Handle<WorldAsset>, transform: Transform, height: f32) -> Self {
        PieceArt { look: PieceLook::Model { scene, transform, height }, tint: false, base: true, ring: false }
    }

    /// Multiply the picture by the place's `fill`.
    pub fn tinted(mut self) -> Self {
        self.tint = true;
        self
    }

    /// No round base.
    pub fn without_base(mut self) -> Self {
        self.base = false;
        self
    }

    /// The player's pulsing ring under it.
    pub fn with_ring(mut self) -> Self {
        self.ring = true;
        self
    }

    fn extent(&self) -> (f32, f32) {
        let lift = if self.base { 5. } else { 0. };
        match &self.look {
            PieceLook::Picture { size, .. } => ((size.x * 0.5).max(18.), lift + size.y),
            PieceLook::Model { height, .. } => (18., lift + height),
        }
    }
}

/// A registered custom piece, for [`MarkerPiece::Custom`]. Get one from
/// [`MarkerArt::add`] or [`MarkerArt::get`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CustomPiece {
    index: u32,
    half_width: u16,
    top: u16,
}

/// The game's own pieces, by name. Register as many as the game needs, at
/// any time; places spawned with a piece whose art changed are respawned.
///
/// ```no_run
/// # use bevy::prelude::*;
/// # use tmz_map_view::{MarkerArt, MarkerPiece, PieceArt};
/// fn register(mut art: ResMut<MarkerArt>, assets: Res<AssetServer>) {
///     art.add("knight", PieceArt::picture(assets.load("pieces/knight.png"), Vec2::new(24., 44.)).with_ring());
///     art.add("bandit", PieceArt::picture(assets.load("pieces/bandit.png"), Vec2::new(24., 40.)));
///     art.add(
///         "rover",
///         PieceArt::model(
///             assets.load(GltfAssetLabel::Scene(0).from_asset("pieces/rover.glb")),
///             Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)).with_scale(Vec3::splat(20.)),
///             18.,
///         ),
///     );
/// }
/// // Later, for a place: `piece: MarkerPiece::Custom(art.get("knight").unwrap())`.
/// ```
#[derive(Resource, Default)]
pub struct MarkerArt {
    names: HashMap<String, u32>,
    art: Vec<PieceArt>,
}

impl MarkerArt {
    /// Registers `art` under `name`, replacing art of the same name.
    pub fn add(&mut self, name: impl Into<String>, art: PieceArt) -> CustomPiece {
        let name = name.into();
        let index = match self.names.get(&name) {
            Some(&index) => {
                self.art[index as usize] = art;
                index
            }
            None => {
                self.art.push(art);
                let index = self.art.len() as u32 - 1;
                self.names.insert(name, index);
                index
            }
        };
        self.piece(index)
    }

    /// The piece registered under `name`.
    pub fn get(&self, name: &str) -> Option<CustomPiece> {
        self.names.get(name).map(|&index| self.piece(index))
    }

    /// The art behind `piece`.
    pub fn art(&self, piece: CustomPiece) -> Option<&PieceArt> {
        self.art.get(piece.index as usize)
    }

    fn piece(&self, index: u32) -> CustomPiece {
        let (half_width, top) = self.art[index as usize].extent();
        let unit = |v: f32| v.clamp(0., u16::MAX as f32).ceil() as u16;
        CustomPiece { index, half_width: unit(half_width), top: unit(top) }
    }
}

/// A picture that turns to face the camera.
#[derive(Component)]
pub struct FaceCamera;

/// Turns pictures to the camera. The pieces above them only move and scale,
/// so the camera's rotation is theirs.
pub fn face_camera(
    camera: Single<&Transform, (With<CityCamera>, Without<FaceCamera>)>,
    mut pictures: Query<&mut Transform, With<FaceCamera>>,
) {
    for mut transform in &mut pictures {
        if transform.rotation != camera.rotation {
            transform.rotation = camera.rotation;
        }
    }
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
        quad: meshes.add(Rectangle::new(1., 1.)),
        icons,
        colors: BTreeMap::new(),
        pictures: HashMap::new(),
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
    fn picture(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        image: &Handle<Image>,
        tint: Color,
    ) -> Handle<StandardMaterial> {
        let c = tint.to_linear();
        let key = [c.red, c.green, c.blue, c.alpha].map(f32::to_bits);
        self.pictures
            .entry((image.id(), key))
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: tint,
                    base_color_texture: Some(image.clone()),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .clone()
    }
    /// Spawns `piece` under `parent`. `art` holds custom pieces.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &mut self,
        parent: &mut ChildSpawnerCommands,
        materials: &mut Assets<StandardMaterial>,
        art: &MarkerArt,
        piece: MarkerPiece,
        fill: Color,
        accent: Color,
        offset: Vec3,
    ) {
        let custom = match piece {
            MarkerPiece::Custom(custom) => match art.art(custom) {
                Some(custom) => Some(custom.clone()),
                None => return self.spawn(parent, materials, art, MarkerPiece::Sign("?"), fill, accent, offset),
            },
            _ => None,
        };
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
                if custom.as_ref().is_none_or(|custom| custom.base) {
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
                }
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
                    MarkerPiece::Custom(_) => {
                        let custom = custom.as_ref().expect("custom art");
                        let lift = Vec3::Z * if custom.base { 5. } else { 0. };
                        match &custom.look {
                            PieceLook::Picture { image, size } => {
                                let tint = if custom.tint { fill } else { Color::WHITE };
                                let material = self.picture(materials, image, tint);
                                p.spawn((
                                    FaceCamera,
                                    Transform::from_translation(lift),
                                    Visibility::Inherited,
                                    Pickable::IGNORE,
                                ))
                                .with_children(|p| {
                                    p.spawn((
                                        Mesh3d(self.quad.clone()),
                                        MeshMaterial3d(material),
                                        Transform::from_translation(Vec3::Y * size.y * 0.5)
                                            .with_scale(size.extend(1.)),
                                        Pickable::IGNORE,
                                        bevy::light::NotShadowCaster,
                                    ));
                                });
                            }
                            PieceLook::Model { scene, transform, .. } => {
                                p.spawn((
                                    WorldAssetRoot(scene.clone()),
                                    Transform::from_translation(lift) * *transform,
                                    Visibility::Inherited,
                                    Pickable::IGNORE,
                                ));
                            }
                        }
                    }
                }
                if piece == MarkerPiece::Player || custom.as_ref().is_some_and(|custom| custom.ring) {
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
    piece_hit_rect(camera, tf, anchor, role, MarkerPiece::Flag, extra)
}

/// [`marker_hit_rect`] for `piece`, which may be wider or taller than the
/// built-in pieces.
pub fn piece_hit_rect(
    camera: &Camera,
    tf: &GlobalTransform,
    anchor: Vec3,
    role: MapRole,
    piece: MarkerPiece,
    extra: bool,
) -> Option<Rect> {
    let (half_width, top) = piece.extent();
    let point = camera.world_to_viewport(tf, anchor).ok()?;
    let unit = camera.world_to_viewport(tf, anchor + Vec3::X).ok()?;
    let scale = marker_size(role) / point.distance(unit).max(0.001);
    let mut lo = Vec2::splat(f32::INFINITY);
    let mut hi = Vec2::splat(f32::NEG_INFINITY);
    let radius = half_width.max(if role == MapRole::Player { 28. } else { 18. });
    for x in [if extra { (-64f32).min(-radius) } else { -radius }, radius] {
        for y in [-radius, radius] {
            for z in [0., top] {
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

#[cfg(test)]
mod art_tests {
    use super::*;
    use crate::{MapEntityCache, MapScene, ScenePlace, sync_map_scene};

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<MarkerArt>()
            .init_resource::<MapScene>()
            .init_resource::<MapEntityCache>()
            .add_systems(Startup, setup_markers)
            .add_systems(Update, sync_map_scene);
        app
    }

    fn show(app: &mut App, piece: MarkerPiece) {
        let mut scene = app.world_mut().resource_mut::<MapScene>();
        scene.places = vec![ScenePlace {
            id: "a".into(),
            position: Vec3::ZERO,
            role: MapRole::Place,
            piece,
            fill: Color::srgb(1., 0., 0.),
            accent: Color::WHITE,
            travels: false,
            companion: None,
            labels: vec![],
        }];
        scene.revision += 1;
        app.update();
    }

    fn count<T: Component>(app: &mut App) -> usize {
        app.world_mut().query_filtered::<(), With<T>>().iter(app.world()).count()
    }

    #[test]
    fn games_register_many_pieces_by_name() {
        let mut art = MarkerArt::default();
        let image = Handle::<Image>::default();
        let knight = art.add("knight", PieceArt::picture(image.clone(), Vec2::new(24., 44.)));
        let rover = art.add("rover", PieceArt::model(Handle::default(), Transform::IDENTITY, 30.).without_base());
        assert_ne!(knight, rover);
        assert_eq!(art.get("knight"), Some(knight));
        assert_eq!(art.get("bishop"), None);
        assert_eq!(MarkerPiece::Custom(knight).extent(), (18., 49.));
        assert_eq!(MarkerPiece::Custom(rover).extent(), (18., 30.));
        // The same name replaces the art and keeps its slot.
        let big = art.add("knight", PieceArt::picture(image, Vec2::new(80., 90.)));
        assert_eq!(art.get("knight"), Some(big));
        assert_eq!(MarkerPiece::Custom(big).extent(), (40., 95.));
        assert!(matches!(art.art(knight).unwrap().look, PieceLook::Picture { size, .. } if size.x == 80.));
    }

    #[test]
    fn pictures_and_models_spawn_and_missing_art_shows_a_sign() {
        let mut app = app();
        app.update();
        let knight = app.world_mut().resource_mut::<MarkerArt>().add(
            "knight",
            PieceArt::picture(Handle::default(), Vec2::new(24., 44.)).tinted().with_ring(),
        );
        show(&mut app, MarkerPiece::Custom(knight));
        assert_eq!(count::<FaceCamera>(&mut app), 1);
        assert_eq!(count::<PlayerPulse>(&mut app), 1);
        let tinted = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .iter()
            .any(|(_, m)| m.unlit && m.base_color == Color::srgb(1., 0., 0.) && m.base_color_texture.is_some());
        assert!(tinted, "the picture is tinted by the place's fill");

        // Replacing the art redraws the place, though its description is the same.
        app.world_mut().resource_mut::<MarkerArt>().add(
            "knight",
            PieceArt::model(Handle::default(), Transform::IDENTITY, 20.),
        );
        app.update();
        assert_eq!(count::<FaceCamera>(&mut app), 0);
        assert_eq!(count::<WorldAssetRoot>(&mut app), 1);

        // Art from another registry: a `?` sign instead of nothing.
        let stray = MarkerArt::default().add("x", PieceArt::picture(Handle::default(), Vec2::ONE));
        let stray = CustomPiece { index: 7, ..stray };
        show(&mut app, MarkerPiece::Custom(stray));
        assert_eq!(count::<WorldAssetRoot>(&mut app), 0);
        assert_eq!(count::<Mesh3d>(&mut app), 4, "base, base, post and sign");
    }

    #[test]
    fn tall_pieces_are_clickable_to_the_top() {
        use bevy::camera::CameraProjection;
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
        let anchor = Vec3::new(0., 0., 80.);
        let tf = GlobalTransform::from(
            Transform::from_translation(anchor + Vec3::new(0., -0.8, 0.6) * 900.).looking_at(anchor, Vec3::Y),
        );
        let tall = MarkerArt::default().add("tower", PieceArt::picture(Handle::default(), Vec2::new(60., 140.)));
        let small = marker_hit_rect(&camera, &tf, anchor, MapRole::Place, false).unwrap();
        let big = piece_hit_rect(&camera, &tf, anchor, MapRole::Place, MarkerPiece::Custom(tall), false).unwrap();
        assert!(big.height() > small.height() * 1.8 && big.width() > small.width());
        assert_eq!(
            piece_hit_rect(&camera, &tf, anchor, MapRole::Place, MarkerPiece::Flag, false),
            Some(small)
        );
    }
}
