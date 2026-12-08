# User guide

This guide walks through building a game map with the three crates, from a
JSON description of a city to an interactive 3D view in Bevy. Every snippet
is taken from the runnable example in
[`crates/tmz_map_view/examples/riverside.rs`](../crates/tmz_map_view/examples/riverside.rs):

```sh
cargo run --release -p tmz_map_view --example riverside
```

![The Riverside sample city](images/city-day.jpg)

- [How the pieces fit](#how-the-pieces-fit)
- [1. Describe a city](#1-describe-a-city)
- [2. Query the graph](#2-query-the-graph)
- [3. Generate terrain](#3-generate-terrain)
- [4. Bake the city](#4-bake-the-city)
- [5. Show it in Bevy](#5-show-it-in-bevy)
- [6. Place markers and labels](#6-place-markers-and-labels)
- [7. Handle clicks](#7-handle-clicks)
- [8. Routes, travel and fog](#8-routes-travel-and-fog)
- [9. Light, seasons and weather](#9-light-seasons-and-weather)
- [10. Route following without Bevy](#10-route-following-without-bevy)
- [Performance](#performance)
- [Troubleshooting](#troubleshooting)

## How the pieces fit

```text
city.json ──► tmz_map::Map ──► tmz_terrain::baked::bake_city ──► bytes ──► tmz_map_view
 (you write)   (graph, rules)      (offline, e.g. build.rs)                  (Bevy plugin)
```

| Crate | Bevy? | What it does |
|---|---|---|
| `tmz_map` | no | The city graph: places, edges, districts, rivers, areas. Movement queries. Route sampling and journeys. |
| `tmz_terrain` | no | Procedural terrain, roads, buildings and forests generated from the graph, baked into a compact binary. |
| `tmz_map_view` | yes | Draws a baked city: camera, lighting, markers, labels, fog of war, route highlights, a travelling piece. |

The view never makes game decisions. Your game decides where the player is,
which places matter, where a click leads, and when to travel. The view draws
what you describe and reports what the player clicked.

```toml
[dependencies]
tmz_map = "0.2"
tmz_terrain = "0.2"
tmz_map_view = "0.2"   # only if you use Bevy
```

## 1. Describe a city

A city is a JSON document that deserializes into [`tmz_map::City`]:

```json
{
  "id": "riverside",
  "name": "Riverside",
  "districts": [
    {"id": "old_town", "name": "Old Town", "pos": [760, 660], "style": "old_town"}
  ],
  "rivers": [
    {"name": "Silver River", "points": [[1150, -150], [1060, 520], [1120, 1350]]}
  ],
  "areas": [
    {"kind": "forest", "pos": [350, 1250], "radius": 300},
    {"kind": "park", "pos": [760, 665], "radius": 60}
  ],
  "nodes": [
    {"id": "central", "name": "Central Station", "type": "hub", "pos": [900, 760], "district": "old_town"},
    {"id": "market", "name": "Market", "type": "shop", "pos": [800, 700], "district": "old_town"}
  ],
  "edges": [
    ["central", "market"],
    ["central", "university", "tram"]
  ]
}
```

**Coordinates.** Positions are in map units, roughly metres. X grows to the
east and Y grows to the **south**, like screen coordinates.
`tmz_map_view::world` converts a map position into Bevy world space, where +Y
is north.

**Nodes** are the places your game cares about. `type` is free text for your
game. The terrain treats two types specially: `university` grows a campus and
`abandoned` grows a ruin. Every node builds up the land around it, so space
nodes 100–150 units apart for a continuous town. A single node makes a
hamlet.

**Edges** connect two nodes and become streets. An optional third element
sets the kind: `walk` (the default), `bus`, `tram` or `train`. Bus edges draw
as avenues, and tram and train edges draw as tracks.

**Districts** name neighbourhoods and choose their architecture. A node
belongs to a district through its `district` field. Styles:

| Style | Looks like |
|---|---|
| `old_town` | Small blocks of narrow plastered houses under steep gabled roofs |
| `urban` (default) | Perimeter blocks around courtyards, hipped or flat roofs, shop fronts |
| `towers` | Glass high-rises on podiums, with parapets and rooftop plant rooms |
| `suburb` | Detached houses with gardens |
| `village` | Scattered houses |

Districts don't end at a hard line. Each block decides how built-up it is
from the density around it, so buildings thin out and get lower towards the
edge of town, and neighbouring styles mix where districts meet. The street
grid turns smoothly between districts and lines up with your edges and
rivers.

**Rivers** are polylines carved into the terrain. **Areas** are circles of
`forest` or `park`. Land outside the town becomes farmland: fields that follow
the roads and rivers, small near town and large far out, with hedgerows, dirt
tracks, woods and the odd farmstead.

The sample city, [`riverside.json`](../crates/tmz_map_view/examples/riverside.json),
uses every one of these.

## 2. Query the graph

```rust
use tmz_map::{City, Map};

let city: City = serde_json::from_str(&json)?;
let map = Map::from(city);                 // builds the lookup tables

let station = map.node("central").unwrap();
for next in map.neighbours("central") { /* adjacent node IDs */ }
let steps = map.hops("central");           // BTreeMap<id, edges away>
let cost = map.distances("central");       // movement cost, see below
```

`Map::distances` returns hop counts. If the city includes the optional
`navigation` block, which holds precomputed street distances, it returns
movement points instead. `Map::movement_unit` gives you the matching word for
the UI.

If you deserialize a `Map` directly instead of a `City`, call
`map.build(None)` once before querying it. `map.build(Some(city))` layers a
map's own nodes and edges over a shared base city. That way several levels
can reuse one city.

## 3. Generate terrain

`tmz_terrain::generate` turns the graph into a grid of 3-unit texels: ground,
roads, water, buildings, forest and fields. You can render that grid straight
to pixels, one palette per season:

```rust
use tmz_terrain::{Season, generate};

let terrain = generate(&map, 1);                 // seed
let rgba: Vec<u8> = terrain.render(Season::Winter); // terrain.width × terrain.height
```

![Terrain in summer, autumn, winter and spring](images/terrain-seasons.jpg)

This is how you get 2D maps and minimaps. To preview any city file:

```sh
cargo run --release -p tmz_terrain --example preview -- city.json out_dir/
```

## 4. Bake the city

The 3D view doesn't generate anything at runtime. It loads a **baked city**:
the ground mesh, building and road meshes, trees, water and the street
geometry between adjacent nodes, packed into one byte buffer.

```rust
let bytes: Vec<u8> = tmz_terrain::baked::bake_city(&map);
```

Baking takes about a second for a small city and longer for a large one. A
shipped game should bake ahead of time, for example in a build script:

```rust
// build.rs  (add tmz_map, tmz_terrain and serde_json to [build-dependencies])
fn main() {
    println!("cargo::rerun-if-changed=assets/city.json");
    let json = std::fs::read_to_string("assets/city.json").unwrap();
    let map = tmz_map::Map::from(serde_json::from_str::<tmz_map::City>(&json).unwrap());
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("city.bin");
    std::fs::write(out, tmz_terrain::baked::bake_city(&map)).unwrap();
}
```

```rust
// In the game:
static CITY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/city.bin"));
```

`baked::map_fingerprint(&map)` hashes everything the bake depends on. Use it
as a cache key if you bake several maps.

Re-bake when you upgrade the crates. Newer versions read older bakes, but
not the other way round, and only a fresh bake gets the new generator. Since
0.2, procedural bakes (`HTCITY10`) also carry the field layout, so the view
draws field edges, hedges and tracks sharp at any zoom.

**Real-world cities.** `tmz_terrain::real::RealCity` holds elevation, road,
building and land-use data for a real place. Pass it to
`baked::bake_city_with_sources` to put your gameplay graph on real geography,
or to `baked::bake_geography` for scenery with no graph. If the source data
comes from OpenStreetMap, credit it in your game.

## 5. Show it in Bevy

Add `MapViewPlugin` and give it the baked bytes through the `CityView`
resource:

```rust
use bevy::prelude::*;
use tmz_map_view::*;
use tmz_terrain::Season;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, MapViewPlugin))
        .add_systems(Startup, describe_city)
        .add_systems(Update, frame_city
            .after(MapViewSystems::LoadCity)
            .before(MapViewSystems::DriveCamera))
        .run();
}

fn describe_city(mut city: ResMut<CityView>) {
    city.source = Some(CitySource {
        key: "riverside".into(),       // change the key when the bytes change
        bytes: CITY.into(),            // Cow<'static, [u8]>
        season: Season::Summer,        // change it to reload with another palette
    });
}
```

The plugin spawns its own camera (`CityCamera`) and sun. Once the city has
loaded, `CityView::bounds` and `CityView::revision` are set. That's when you
point the camera at it:

```rust
fn frame_city(city: Res<CityView>, mut camera: ResMut<CameraControl>, mut done: Local<u64>) {
    let Some(bounds) = city.bounds else { return };
    if *done == city.revision { return }
    *done = city.revision;

    let height = city.navigation_height.max(MAP_HEIGHT);
    camera.bounds = Some(bounds);             // the focus stays inside the city
    camera.focus = (bounds.min + bounds.max) * 0.5;
    camera.ground_height = height;
    camera.focus_height = height;
    camera.zoom = 0.9;                        // world units per pixel
}
```

`CameraControl` holds the camera state. The player pans with drag and
WASD/arrow keys and zooms with the wheel, between `MIN_ZOOM` and `MAX_ZOOM`.
Set `camera.target` to glide somewhere, or `camera.active = false` to take
over the camera entirely.

### System order

Your systems run between the plugin's steps. Write each resource before the
step that reads it:

| Set | Schedule | Reads / does |
|---|---|---|
| `LoadCity` | Update | `CityView::source` → loads the city, sets `bounds` |
| `Pointer` | Update | mouse → writes `MapPointer::clicked` |
| `GlideZoom` | Update | smooths the wheel zoom |
| `DriveCamera` | Update | `CameraControl` → moves the camera |
| `Fog` | Update | `Exploration` → fog of war |
| `Scene` | Update | `MapScene` → spawns markers and labels |
| `Overlays` | Update | `RouteOverlay`, `MapLighting`, `Weather` |
| `Markers` | PostUpdate | `TravelMotion` → moves the travelling piece |
| `Labels` | PostUpdate | `LabelObstacles` → lays out labels |

## 6. Place markers and labels

Describe your places in the `MapScene` resource and bump `revision` whenever
the list changes. The view keeps one entity group per place and only respawns
the places that changed.

```rust
fn describe_places(mut scene: ResMut<MapScene>, positions: Res<Positions>) {
    scene.key = "riverside".into();      // a new key despawns everything
    scene.places = vec![ScenePlace {
        id: "central".into(),
        position: positions["central"],  // Vec3, see below
        role: MapRole::Landmark,
        piece: MarkerPiece::Sign("T"),
        fill: Color::srgb(0.2, 0.5, 0.9),
        accent: Color::WHITE,
        travels: false,
        companion: None,
        labels: vec![SceneLabel {
            key: "name".into(),
            text: "Central Station".into(),
            size: 15.,
            color: Color::WHITE,
            role: MapRole::Landmark,
            offset: 10.,
        }],
    }];
    scene.revision += 1;
}
```

**Where pieces stand.** `CityView::places` holds one baked place per map
node, with its `id`, `name`, `kind` and world `position` on the ground. Put
pieces above it on the navigation plane, over the tallest building, so
they're never hidden:

```rust
let height = city.navigation_height.max(MAP_HEIGHT);
let positions: BTreeMap<String, Vec3> = city
    .places
    .iter()
    .map(|p| (p.id.clone(), Vec2::new(p.position[0], p.position[1]).extend(height)))
    .collect();
```

For cities baked on real geography, `places` holds that geography's named
points of interest instead; convert your nodes with `world(node.pos)`.

**Pieces.** `MarkerPiece` has `Player` (a pawn with a pulsing ring),
`SpikedPawn`, `DiamondPawn`, `HattedPawn`, `Flag`, `House`, and `Sign(symbol)`.
A sign shows one of the symbols in `MarkerSymbols`. The defaults are
`? ⌂ U € F B T • ★ !`. Insert your own `MarkerSymbols` resource before the
plugin starts to change them.

**Roles.** `MapRole` decides marker size, label priority, and the zoom level
at which a label appears. `Player`, `Goal` and `Threat` always win over
`Place` and `Street`.

**Labels and your UI.** Labels stay inside the camera's viewport. If your UI
covers part of the screen, tell the view which rectangles to keep clear, and
optionally a smaller viewport, before `MapViewSystems::Labels`:

```rust
fn label_space(window: Single<&Window>, mut obstacles: ResMut<LabelObstacles>) {
    obstacles.viewport = Rect::new(0., 0., window.width(), window.height());
    obstacles.reserved = vec![/* your side panel, top bar... */];
}
```

Leave `viewport` empty to use the whole camera viewport.

## 7. Handle clicks

After `MapViewSystems::Pointer`, `MapPointer::clicked` holds the screen
position of a click on the map. A drag doesn't count as a click. Ask the scene
which place was hit:

```rust
fn on_click(
    pointer: Res<MapPointer>,
    scene: Res<MapScene>,
    control: Res<CameraControl>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
) {
    let Some(click) = pointer.clicked else { return };
    let (camera, transform) = *camera;
    if let Some(id) = scene.pick(click, control.zoom, camera, transform) {
        // Your game decides what clicking `id` means.
    }
}
```

Set `pointer.over_ui = true` while the mouse is over your own UI, or
`pointer.enabled = false` to ignore the mouse entirely.

## 8. Routes, travel and fog

**Street geometry.** The bake stores the street path between every pair of
adjacent nodes in `CityView::streets.links`. Each link joins `a` and `b`
through shared road pieces (`indices` into `streets.shared`), plus its own
`segments`. To route along a path of nodes, collect one group of segments per
road piece:

```rust
fn walking_groups(streets: &StreetRoutes, path: &[String]) -> Vec<Vec<[[f32; 3]; 2]>> {
    let mut groups = Vec::new();
    for pair in path.windows(2) {
        let Some(link) = streets.links.iter().find(|l|
            (l.a == pair[0] && l.b == pair[1]) || (l.a == pair[1] && l.b == pair[0])) else { continue };
        let mut roads: Vec<_> = link.indices.iter().map(|&i| streets.shared[i].segments.clone()).collect();
        if !link.segments.is_empty() { roads.push(link.segments.clone()); }
        if link.a != pair[0] { roads.reverse(); }
        groups.extend(roads);
    }
    groups
}
```

Path finding is your game's job, because it knows which edges are open. The
example uses a plain breadth-first search over `Map::neighbours`.

**Highlight a route.** Dots flow along the street from `from`:

```rust
overlay.route_color = Color::srgb(1., 0.85, 0.3);
overlay.set_route(from, groups);      // overlay: ResMut<RouteOverlay>
```

`RouteOverlay` can also draw `outlines` (closed rings) and `pins`.

**Move a piece.** Give the player's `ScenePlace` `travels: true`, then:

```rust
travel.place(start);                                         // stand still
travel.start(order_travel_path(from, to, groups));           // hop along the street
travel.tick(time.delta_secs());                              // every frame
if !travel.busy() { /* arrived */ }
```

`order_travel_path` orients each road piece so the path runs continuously
from `from` to `to`.

**Fog of war.** The view hides ground the player hasn't explored. Reveal it
around the player as they move:

```rust
exploration.reveal(seed, map_id, bounds, player_position.truncate());
```

`Exploration` remembers what each map has revealed. `export_save` and
`restore` let you persist it. Route dots only show over explored ground. If
you don't want fog at all, call `exploration.chart_for_playtest()` after the
first `reveal`, like the example does.

## 9. Light, seasons and weather

![Night in autumn](images/city-night.jpg)

`MapLighting` is a resource:

```rust
commands.insert_resource(MapLighting::season(Season::Winter)); // afternoon sun
commands.insert_resource(MapLighting::night(Season::Autumn));  // moon and lit windows
commands.insert_resource(MapLighting {
    sun_elevation: 5.,
    sun_azimuth: 250.,
    sun_color: Color::srgb(1., 0.57, 0.38),
    city_lights: true,
    ..MapLighting::season(Season::Summer)           // dusk
});
```

`shadows` and `ambient_occlusion` can be switched off for slower GPUs.
Ambient occlusion isn't available on WebGL2/WebGPU. The `Weather` resource
adds falling snow, leaves or petals. You choose the `WeatherStyle`, and `top` and
`right` keep the particles clear of your HUD.

The season in `CitySource` picks the ground and tree palette, and changing it
reloads the city. The season in `MapLighting` only changes the light.

![Winter](images/city-winter.jpg)

## 10. Route following without Bevy

`tmz_map::route` moves things along polylines with no engine attached. It's
useful for servers, tests, or other engines:

```rust
use std::time::Duration;
use tmz_map::route::{Journey, Route};

let route = Route::new(vec![[0., 0., 0.], [100., 0., 0.], [100., 50., 0.]]).expect("finite points");
assert_eq!(route.length(), 150.0);
let halfway = route.sample(0.5);           // [75, 0, 0]: by distance, not by vertex

let mut journey = Journey::new(route, "market", Duration::from_secs(3));
while journey.advance(Duration::from_millis(16)).is_none() {
    let [x, y, z] = journey.position();    // draw the piece here
}
// `advance` returned Some("market") exactly once, on arrival.
```

`Route::from_road_groups` joins road pieces stored in either direction, the
same way `order_travel_path` does. `tmz_map::camera::CameraRig` provides a
framerate-independent follow camera, with eye, target and up vectors for any
renderer.

## Performance

- **Bake offline.** See [section 4](#4-bake-the-city).
- **Don't redraw a still map.** Bevy redraws continuously by default. Insert
  `tmz_map_view::pacing::reactive(20., 4.)` as your `WinitSettings`. The map
  then runs at full rate only while the camera or a piece moves.
- **Build dependencies with optimization**, even in debug builds. Bevy is
  slow unoptimized:

  ```toml
  [profile.dev.package."*"]
  opt-level = 3
  ```

## Troubleshooting

| Symptom | Cause |
|---|---|
| The window stays empty | `CityView::source` was never set. (Bytes that aren't a baked city make `LoadCity` panic.) |
| Markers are missing | They're below the roofs. Stand them at `navigation_height.max(MAP_HEIGHT)`. Also, low-priority roles hide when you zoom out. |
| Labels are missing | `LabelObstacles::viewport` or `reserved` covers them, or the role hides labels at this zoom. See [section 6](#6-place-markers-and-labels). |
| The route has no dots | The ground under the route isn't explored. See *Fog of war*. |
| The camera can't reach part of the map | `CameraControl::bounds` is from an older city. Refresh it when `CityView::revision` changes. |
| Linux build fails linking `alsa` or `udev` | Install Bevy's system dependencies: `libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`. |
