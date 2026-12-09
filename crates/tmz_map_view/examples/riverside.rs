//! A complete host for `tmz_map_view`: bakes a city graph, shows it in 3D,
//! marks a few places, and walks a piece to any place you click.
//!
//! ```text
//! cargo run --release -p tmz_map_view --example riverside
//! cargo run --release -p tmz_map_view --example riverside -- --season winter --night
//! cargo run --release -p tmz_map_view --example riverside -- --overview --screenshot city.png
//! cargo run --release -p tmz_map_view --example riverside -- path/to/city.json
//! cargo run --release -p tmz_map_view --example riverside -- --theme medieval --castle old_33
//! cargo run --release -p tmz_map_view --example riverside -- --pieces
//! cargo run --release -p tmz_map_view --example riverside -- --broken
//! ```
//!
//! Drag or WASD to move, wheel to zoom, click a marked place to travel there.
//! Without a path it shows `riverside.json`, the sample city beside this file.
//!
//! `--theme` takes `medieval`, `mars`, `future`, `crystal` (the files in
//! `themes/`) or a path to your own theme JSON. The crystal theme's spires
//! come from [`Crystals`], an architect written here, as a game would.
//! `--castle NODE` keeps a landmark circle clear around a node and builds a
//! castle there from Bevy shapes, the way a game places its own models.
//! `--pieces` swaps the pawns for the game's own pictures (drawn in code
//! here; a game loads PNGs), registered in `MarkerArt`.
//! `--broken` draws the broken world (`Restoration`); every place the piece
//! reaches is repaired, growing out from where it stands.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use tmz_map::{City, Map};
use tmz_map_view::{
    CameraControl, CityCamera, LabelObstacles, MAP_HEIGHT, CitySource, CityView, Exploration, MapLighting, MapPointer, MapRole,
    MapScene, MapViewPlugin, MapViewSystems, MarkerArt, MarkerPiece, PieceArt, Restoration, RouteOverlay, SceneLabel,
    ScenePlace, TravelMotion, order_travel_path,
};
use tmz_terrain::architect::{Architect, Builder, BuildingLot, Paint};
use tmz_terrain::theme::{Rgb, Theme};
use tmz_terrain::{Season, baked::{bake_city, bake_themed}, street_routes::StreetRoutes};

const SAMPLE_CITY: &str = include_str!("riverside.json");
/// Shaders compile in the background for the first few seconds.
const SCREENSHOT_FRAME: u32 = 360;

/// Everything this host knows: the gameplay graph and where the player is.
#[derive(Resource)]
struct Host {
    map: Map,
    bytes: Vec<u8>,
    season: Season,
    /// World position of each node's piece.
    positions: BTreeMap<String, Vec3>,
    /// Street geometry between adjacent nodes, from the baked city.
    streets: Arc<StreetRoutes>,
    player: String,
    goal: String,
    overview: bool,
    screenshot: Option<String>,
    frame: u32,
    /// Node with a castle on it (`--castle`).
    castle: Option<String>,
    /// Draw the game's own pieces (`--pieces`).
    pieces: bool,
}

fn main() {
    let mut path = None;
    let mut season = Season::Summer;
    let mut night = false;
    let mut overview = false;
    let mut screenshot = None;
    let mut theme = None;
    let mut castle = None;
    let mut pieces = false;
    let mut broken = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--season" => season = Season::from_id(&args.next().expect("--season NAME")),
            "--night" => night = true,
            "--overview" => overview = true,
            "--screenshot" => screenshot = Some(args.next().expect("--screenshot FILE")),
            "--theme" => theme = Some(args.next().expect("--theme NAME|FILE")),
            "--castle" => castle = Some(args.next().expect("--castle NODE")),
            "--pieces" => pieces = true,
            "--broken" => broken = true,
            other => path = Some(other.to_owned()),
        }
    }
    let json = match path {
        Some(path) => std::fs::read_to_string(&path).expect("readable city JSON"),
        None => SAMPLE_CITY.to_owned(),
    };
    let mut city: City = serde_json::from_str(&json).expect("valid city JSON");
    // A landmark keeps the ground clear for the game's own model.
    if let Some(id) = &castle {
        let node = city.nodes.iter_mut().find(|n| &n.id == id).expect("--castle names a node");
        node.landmark = Some(tmz_map::Landmark { radius: 42.0, height: 40.0 });
    }
    let map = Map::from(city);

    // Real games bake in a build script and ship the bytes; baking a small
    // procedural city at startup takes about a second in release builds.
    let bytes = match theme {
        None => bake_city(&map),
        Some(name) => {
            let json = match name.as_str() {
                "medieval" => include_str!("themes/medieval.json").to_owned(),
                "mars" => include_str!("themes/mars.json").to_owned(),
                "future" => include_str!("themes/future.json").to_owned(),
                "crystal" => include_str!("themes/crystal.json").to_owned(),
                path => std::fs::read_to_string(path).expect("readable theme JSON"),
            };
            let theme = Theme::from_json(&json).expect("valid theme JSON").with_architect("crystal", Crystals);
            if let Err(problem) = theme.validate() {
                panic!("theme {name}: {problem}");
            }
            bake_themed(&map, Arc::new(theme))
        }
    };

    let player = start_node(&map, &["central", "old_11"]);
    let goal = start_node(&map, &["university", "tow_21"]);
    let lighting = if night { MapLighting::night(season) } else { MapLighting::season(season) };

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: format!("tmz_map_view: {}", map.name),
                resolution: (1280, 800).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(MapViewPlugin)
        .insert_resource(lighting)
        .insert_resource(Restoration { enabled: broken, ..default() })
        .insert_resource(Host {
            map,
            bytes,
            season,
            positions: BTreeMap::new(),
            streets: default(),
            player,
            goal,
            overview,
            screenshot,
            frame: 0,
            castle,
            pieces,
        })
        .add_systems(Startup, (describe_city, register_pieces))
        .add_systems(
            Update,
            (
                (frame_city, describe_places)
                    .chain()
                    .after(MapViewSystems::LoadCity)
                    .before(MapViewSystems::DriveCamera),
                click_to_travel.after(MapViewSystems::Pointer).before(MapViewSystems::Scene),
                advance_travel,
                repair_where_you_stand.after(MapViewSystems::Scene),
                build_castle.after(MapViewSystems::LoadCity),
                label_space.before(MapViewSystems::Labels),
                timed_screenshot,
            ),
        )
        .run();
}

/// The game's own pieces. A game loads pictures (`assets.load("hero.png")`)
/// or glTF models; this example draws two pictures in code so it needs no
/// asset files. The figure is white and tinted by each place's colour.
fn register_pieces(host: Res<Host>, mut art: ResMut<MarkerArt>, mut images: ResMut<Assets<Image>>) {
    if !host.pieces {
        return;
    }
    let hero = images.add(picture(64, 128, |x, y| {
        // A cloaked figure: round head, a cloak widening to the ground.
        let head = (x - 0.5).hypot(y - 0.8) < 0.17;
        let cloak = y < 0.66 && (x - 0.5).abs() < 0.16 + (0.66 - y) * 0.45;
        let inside = |m: f32| (x - 0.5).hypot(y - 0.8) < 0.17 - m || (y < 0.66 - m && (x - 0.5).abs() < 0.16 + (0.66 - y) * 0.45 - m);
        (head || cloak).then(|| if inside(0.04) { [255, 255, 255] } else { [30, 30, 40] })
    }));
    let banner = images.add(picture(64, 128, |x, y| {
        // A banner on a pole.
        let pole = (x - 0.2).abs() < 0.035;
        let cloth = x > 0.2 && x < 0.85 && y > 0.45 && y < 0.95 - (x - 0.2) * 0.25;
        if pole {
            Some([60, 45, 30])
        } else {
            cloth.then(|| if (y - 0.72).abs() < 0.05 { [250, 220, 90] } else { [255, 255, 255] })
        }
    }));
    art.add("hero", PieceArt::picture(hero, Vec2::new(24., 48.)).tinted().with_ring());
    art.add("banner", PieceArt::picture(banner, Vec2::new(24., 48.)).tinted().without_base());
}

/// An sRGB picture from `paint(x, y)` with x right and y up in 0..1;
/// `None` is transparent.
fn picture(width: u32, height: u32, paint: impl Fn(f32, f32) -> Option<[u8; 3]>) -> Image {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        for column in 0..width {
            let (x, y) = ((column as f32 + 0.5) / width as f32, 1. - (row as f32 + 0.5) / height as f32);
            data.extend(match paint(x, y) {
                Some([r, g, b]) => [r, g, b, 255],
                None => [0, 0, 0, 0],
            });
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d { width, height, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        default(),
    )
}

/// Crystal spires instead of houses: a cluster of hexagonal shards per lot,
/// in the style's roof colours. Registered on the theme by name; a style
/// uses it with `"architect": "crystal"`.
struct Crystals;

impl Architect for Crystals {
    fn build(&self, lot: &BuildingLot, out: &mut Builder) {
        let colors = &lot.spec.roof_colors;
        let shards = 1 + (lot.roll(1) * 3.0) as usize;
        let across = [-lot.axis[1], lot.axis[0]];
        for k in 0..shards {
            let roll = |salt: u64| lot.roll(salt * 16 + k as u64);
            // Somewhere inside the lot, smaller towards its edges.
            let (s, t) = ((roll(2) - 0.5) * lot.half[0], (roll(3) - 0.5) * lot.half[1]);
            let centre = [
                lot.centre[0] + lot.axis[0] * s + across[0] * t,
                lot.centre[1] + lot.axis[1] * s + across[1] * t,
            ];
            let radius = lot.half[1].min(lot.half[0]) * (0.35 + 0.3 * roll(4));
            let height = lot.eave * (1.0 + 1.4 * roll(5));
            let shoulder = lot.base + height * 0.72;
            let tip = [centre[0], centre[1], lot.base + height];
            let turn = roll(6) * std::f32::consts::TAU;
            let ring: Vec<[f32; 2]> = (0..6)
                .map(|i| {
                    let a = turn + i as f32 * std::f32::consts::TAU / 6.0;
                    [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()]
                })
                .collect();
            let color = colors[(lot.tone as usize + k) % colors.len()];
            let shade = |c: Rgb, f: f32| Rgb(c.0.map(|v| (v as f32 * f).min(255.0) as u8));
            for i in 0..6 {
                let (a, b) = (ring[i], ring[(i + 1) % 6]);
                // Alternate facets catch the light differently.
                let facet = Paint::Color(shade(color, if i % 2 == 0 { 1.0 } else { 0.8 }));
                out.face(&[[a[0], a[1], lot.base], [b[0], b[1], lot.base], [b[0], b[1], shoulder], [a[0], a[1], shoulder]], facet.clone());
                out.face(&[[a[0], a[1], shoulder], [b[0], b[1], shoulder], tip], Paint::Color(shade(color, 1.15)));
            }
        }
    }
}

/// The castle on the `--castle` node: the game's own model, placed where
/// the bake put the node, on ground the landmark kept clear.
fn build_castle(
    host: Res<Host>,
    city: Res<CityView>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut built: Local<bool>,
) {
    let Some(id) = &host.castle else { return };
    let Some(place) = city.places.iter().find(|p| &p.id == id) else { return };
    if *built {
        return;
    }
    *built = true;
    let ground = Vec3::new(place.position[0], place.position[1], place.position[2] - 2.0);
    let stone = materials.add(Color::srgb(0.62, 0.58, 0.52));
    let slate = materials.add(Color::srgb(0.30, 0.32, 0.38));
    let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let mut part = |mesh: Mesh, material: &Handle<StandardMaterial>, at: Vec3, rotation: Quat| {
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(ground + at).with_rotation(rotation),
        ));
    };
    // Keep, curtain walls and four round towers with slate cones.
    part(Cuboid::new(22.0, 22.0, 34.0).into(), &stone, Vec3::Z * 17.0, Quat::IDENTITY);
    part(Cone { radius: 15.0, height: 12.0 }.into(), &slate, Vec3::Z * 40.0, upright);
    for (x, y, w, d) in [(0.0, 26.0, 52.0, 3.0), (0.0, -26.0, 52.0, 3.0), (26.0, 0.0, 3.0, 52.0), (-26.0, 0.0, 3.0, 52.0)] {
        part(Cuboid::new(w, d, 16.0).into(), &stone, Vec3::new(x, y, 8.0), Quat::IDENTITY);
    }
    for (x, y) in [(26.0, 26.0), (-26.0, 26.0), (26.0, -26.0), (-26.0, -26.0)] {
        part(Cylinder::new(6.0, 26.0).into(), &stone, Vec3::new(x, y, 13.0), upright);
        part(Cone { radius: 7.5, height: 10.0 }.into(), &slate, Vec3::new(x, y, 31.0), upright);
    }
}

fn start_node(map: &Map, preferred: &[&str]) -> String {
    preferred
        .iter()
        .find(|id| map.node(id).is_some())
        .map(|id| id.to_string())
        .unwrap_or_else(|| map.nodes[0].id.clone())
}

/// 1. Hand the baked bytes to the view. It loads them in `LoadCity`.
fn describe_city(host: Res<Host>, mut city: ResMut<CityView>) {
    city.source = Some(CitySource {
        key: host.map.id.clone(),
        bytes: host.bytes.clone().into(),
        season: host.season,
    });
}

/// 2. Once the city is loaded: frame the camera and lift the fog.
fn frame_city(
    mut host: ResMut<Host>,
    city: Res<CityView>,
    mut camera: ResMut<CameraControl>,
    mut exploration: ResMut<Exploration>,
    window: Single<&Window>,
    mut projection: Single<&mut Projection, With<CityCamera>>,
    mut done: Local<u64>,
) {
    let Some(bounds) = city.bounds else { return };
    if *done == city.revision {
        return;
    }
    *done = city.revision;

    // The bake places every node; pieces stand above it on the navigation
    // plane, over the tallest tower, so buildings never hide them.
    let height = city.navigation_height.max(MAP_HEIGHT);
    host.positions = city
        .places
        .iter()
        .map(|place| (place.id.clone(), Vec2::new(place.position[0], place.position[1]).extend(height)))
        .collect();
    host.streets = city.streets.clone();
    camera.bounds = Some(bounds);
    camera.ground_height = height;
    camera.focus_height = height;
    let player = host.positions.get(&host.player).copied();
    camera.focus = match (host.overview, player) {
        (false, Some(player)) => player.truncate(),
        _ => (bounds.min + bounds.max) * 0.5,
    };
    camera.zoom = 0.9;
    if host.overview
        && let Projection::Perspective(perspective) = &mut **projection
    {
        // Zoom 1 shows one world unit per pixel through a 60° lens.
        let size = bounds.max - bounds.min;
        let fit = (size.x / window.width()).max(size.y / window.height());
        let lens = (std::f32::consts::PI / 6.).tan() / (perspective.fov * 0.5).tan();
        camera.zoom = (fit * 1.05 * lens).max(1.5);
        camera.max_zoom = camera.max_zoom.max(camera.zoom);
        perspective.far = perspective.far.max(size.length() * 4.);
    }

    // The fog only lifts where the host reveals. This demo shows everything.
    if let Some(player) = player {
        exploration.reveal(1, host.map.id.clone(), bounds, player.truncate());
        exploration.chart_for_playtest();
    }
    host.frame = 0;
}

/// 3. Describe the places worth marking. Rebuilt when the player moves.
fn describe_places(
    host: Res<Host>,
    art: Res<MarkerArt>,
    mut scene: ResMut<MapScene>,
    mut overlay: ResMut<RouteOverlay>,
    mut travel: ResMut<TravelMotion>,
    mut described: Local<String>,
) {
    if host.positions.is_empty() || *described == host.player {
        return;
    }
    *described = host.player.clone();
    let label = |text: &str, role| SceneLabel {
        key: "name".into(),
        text: text.into(),
        size: 15.,
        color: Color::WHITE,
        role,
        offset: 10.,
    };
    let custom = |name: &str| art.get(name).map(MarkerPiece::Custom);
    let mut places = Vec::new();
    for node in &host.map.nodes {
        let Some(&position) = host.positions.get(&node.id) else { continue };
        let (role, piece, fill) = if node.id == host.player {
            continue;
        } else if node.id == host.goal {
            (MapRole::Goal, MarkerPiece::Flag, Color::srgb(0.95, 0.75, 0.2))
        } else {
            match node.kind.as_str() {
                "hub" if host.pieces => (MapRole::Landmark, custom("banner").unwrap(), Color::srgb(0.2, 0.5, 0.9)),
                "university" | "bridge" if host.pieces => {
                    (MapRole::Landmark, custom("banner").unwrap(), Color::srgb(0.6, 0.3, 0.8))
                }
                "hub" => (MapRole::Landmark, MarkerPiece::Sign("T"), Color::srgb(0.2, 0.5, 0.9)),
                "university" => (MapRole::Landmark, MarkerPiece::Sign("U"), Color::srgb(0.6, 0.3, 0.8)),
                "bridge" => (MapRole::Landmark, MarkerPiece::Sign("★"), Color::srgb(0.3, 0.7, 0.5)),
                _ => continue,
            }
        };
        places.push(ScenePlace {
            id: node.id.clone(),
            position,
            role,
            piece,
            fill,
            accent: Color::WHITE,
            travels: false,
            companion: None,
            labels: vec![label(&node.name, role)],
        });
    }
    let player = host.positions[&host.player];
    places.push(ScenePlace {
        id: host.player.clone(),
        position: player,
        role: MapRole::Player,
        piece: if host.pieces { custom("hero").unwrap() } else { MarkerPiece::Player },
        fill: Color::srgb(0.9, 0.25, 0.25),
        accent: Color::WHITE,
        travels: true,
        companion: None,
        labels: vec![label("You", MapRole::Player)],
    });
    scene.key = host.map.id.clone();
    scene.places = places;
    scene.revision += 1;

    if !travel.busy() {
        travel.place(player);
    }
    // Show the walking route to the goal.
    let groups = walking_groups(&host, &host.player, &host.goal);
    overlay.route_color = Color::srgb(1., 0.85, 0.3);
    overlay.set_route(player, groups);
}

/// 4. Clicks: the view reports where, the host decides what it means.
fn click_to_travel(
    mut host: ResMut<Host>,
    pointer: Res<MapPointer>,
    scene: Res<MapScene>,
    control: Res<CameraControl>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
    mut travel: ResMut<TravelMotion>,
) {
    let Some(click) = pointer.clicked else { return };
    let (camera, transform) = *camera;
    let Some(id) = scene.pick(click, control.zoom, camera, transform) else { return };
    if id == host.player || travel.busy() {
        return;
    }
    let id = id.to_owned();
    let (from, to) = (host.positions[&host.player], host.positions[&id]);
    travel.start(order_travel_path(from, to, walking_groups(&host, &host.player, &id)));
    // The next goal is wherever we were.
    host.goal = std::mem::replace(&mut host.player, id);
}

/// `--broken`: the place the piece stands on becomes the real world again.
fn repair_where_you_stand(host: Res<Host>, travel: Res<TravelMotion>, mut restoration: ResMut<Restoration>) {
    if !restoration.enabled || travel.busy() || restoration.areas.iter().any(|a| a.id == host.player) {
        return;
    }
    if let Some(at) = host.positions.get(&host.player) {
        restoration.repair(host.player.clone(), at.truncate(), 220.);
    }
}

/// 5. Labels stay inside the viewport and clear of the host's own UI.
fn label_space(window: Single<&Window>, mut obstacles: ResMut<LabelObstacles>) {
    let viewport = Rect::new(0., 0., window.width(), window.height());
    if obstacles.viewport != viewport {
        obstacles.viewport = viewport;
        obstacles.reserved.clear();
    }
}

fn advance_travel(time: Res<Time>, mut travel: ResMut<TravelMotion>) {
    travel.tick(time.delta_secs());
}

/// Street geometry for the shortest walk between two nodes. Each baked link
/// joins two adjacent nodes through shared road pieces.
fn walking_groups(host: &Host, from: &str, to: &str) -> Vec<Vec<[[f32; 3]; 2]>> {
    let streets = &host.streets;
    let mut groups = Vec::new();
    for pair in shortest_path(&host.map, from, to).windows(2) {
        let Some(link) = streets
            .links
            .iter()
            .find(|l| (l.a == pair[0] && l.b == pair[1]) || (l.a == pair[1] && l.b == pair[0]))
        else {
            continue;
        };
        let mut roads: Vec<_> = link.indices.iter().map(|&i| streets.shared[i].segments.clone()).collect();
        if !link.segments.is_empty() {
            roads.push(link.segments.clone());
        }
        if link.a != pair[0] {
            roads.reverse();
        }
        groups.extend(roads);
    }
    groups
}

fn shortest_path(map: &Map, from: &str, to: &str) -> Vec<String> {
    let mut previous: BTreeMap<String, String> = BTreeMap::new();
    let mut queue = VecDeque::from([from.to_owned()]);
    while let Some(node) = queue.pop_front() {
        if node == to {
            let mut path = vec![node];
            while let Some(back) = previous.get(path.last().unwrap()) {
                path.push(back.clone());
            }
            path.reverse();
            return path;
        }
        for next in map.neighbours(&node) {
            if next != from && !previous.contains_key(next) {
                previous.insert(next.clone(), node.clone());
                queue.push_back(next.clone());
            }
        }
    }
    Vec::new()
}

/// `--screenshot FILE`: wait for shaders, save, quit.
fn timed_screenshot(
    mut host: ResMut<Host>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
    mut redraw: MessageWriter<bevy::window::RequestRedraw>,
) {
    let Some(path) = host.screenshot.clone() else { return };
    redraw.write(bevy::window::RequestRedraw);
    host.frame += 1;
    if host.frame == SCREENSHOT_FRAME {
        let _ = std::fs::remove_file(&path);
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path.clone()));
    }
    if host.frame > SCREENSHOT_FRAME + 30 && std::path::Path::new(&path).exists() {
        exit.write(AppExit::Success);
    }
}
