//! A complete host for `tmz_map_view`: bakes a city graph, shows it in 3D,
//! marks a few places, and walks a piece to any place you click.
//!
//! ```text
//! cargo run --release -p tmz_map_view --example riverside
//! cargo run --release -p tmz_map_view --example riverside -- --season winter --night
//! cargo run --release -p tmz_map_view --example riverside -- --overview --screenshot city.png
//! cargo run --release -p tmz_map_view --example riverside -- path/to/city.json
//! ```
//!
//! Drag or WASD to move, wheel to zoom, click a marked place to travel there.
//! Without a path it shows `riverside.json`, the sample city beside this file.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use tmz_map::{City, Map};
use tmz_map_view::{
    CameraControl, CityCamera, LabelObstacles, MAP_HEIGHT, CitySource, CityView, Exploration, MapLighting, MapPointer, MapRole,
    MapScene, MapViewPlugin, MapViewSystems, MarkerPiece, RouteOverlay, SceneLabel, ScenePlace,
    TravelMotion, order_travel_path,
};
use tmz_terrain::{Season, baked::bake_city, street_routes::StreetRoutes};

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
}

fn main() {
    let mut path = None;
    let mut season = Season::Summer;
    let mut night = false;
    let mut overview = false;
    let mut screenshot = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--season" => season = Season::from_id(&args.next().expect("--season NAME")),
            "--night" => night = true,
            "--overview" => overview = true,
            "--screenshot" => screenshot = Some(args.next().expect("--screenshot FILE")),
            other => path = Some(other.to_owned()),
        }
    }
    let json = match path {
        Some(path) => std::fs::read_to_string(&path).expect("readable city JSON"),
        None => SAMPLE_CITY.to_owned(),
    };
    let city: City = serde_json::from_str(&json).expect("valid city JSON");
    let map = Map::from(city);

    // Real games bake in a build script and ship the bytes; baking a small
    // procedural city at startup takes about a second in release builds.
    let bytes = bake_city(&map);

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
        })
        .add_systems(Startup, describe_city)
        .add_systems(
            Update,
            (
                (frame_city, describe_places)
                    .chain()
                    .after(MapViewSystems::LoadCity)
                    .before(MapViewSystems::DriveCamera),
                click_to_travel.after(MapViewSystems::Pointer).before(MapViewSystems::Scene),
                advance_travel,
                label_space.before(MapViewSystems::Labels),
                timed_screenshot,
            ),
        )
        .run();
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
    let mut places = Vec::new();
    for node in &host.map.nodes {
        let Some(&position) = host.positions.get(&node.id) else { continue };
        let (role, piece, fill) = if node.id == host.player {
            continue;
        } else if node.id == host.goal {
            (MapRole::Goal, MarkerPiece::Flag, Color::srgb(0.95, 0.75, 0.2))
        } else {
            match node.kind.as_str() {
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
        piece: MarkerPiece::Player,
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
