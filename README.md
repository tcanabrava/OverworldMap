# Overworld map

3D city maps for board-style and travel games in Rust. Describe a city as a
graph of places and streets. The crates grow terrain, roads and buildings
around it, and [Bevy](https://bevyengine.org) draws the result with markers,
labels, fog of war and pieces that walk the streets.

![A procedurally generated city with markers, labels and a highlighted route](docs/images/city-day.jpg)

| Crate | | What it does |
|---|---|---|
| [`tmz_map`](crates/tmz_map) | no Bevy | City graph: places, streets, districts, rivers. Movement queries, route sampling and journeys. |
| [`tmz_terrain`](crates/tmz_terrain) | no Bevy | Procedural terrain, roads, buildings and forests from the graph, baked into one compact asset. |
| [`tmz_map_view`](crates/tmz_map_view) | Bevy 0.20 | Draws a baked city: camera, lighting, seasons, markers, labels, fog, route highlights, travel. |

Your game keeps the rules. It decides where the player is, what a click
means, and where to travel. The view draws what you describe.

## Try it

```sh
cargo run --release -p tmz_map_view --example riverside
cargo run --release -p tmz_map_view --example riverside -- --season winter --night
```

Drag or use WASD to move, use the wheel to zoom, and click a marked place to
walk there. The sample city is
[`riverside.json`](crates/tmz_map_view/examples/riverside.json).

## Quick start

```toml
[dependencies]
tmz_map = "0.2"
tmz_terrain = "0.2"
tmz_map_view = "0.2"
```

```rust
use bevy::prelude::*;
use tmz_map::{City, Map};
use tmz_map_view::{CameraControl, CitySource, CityView, MapViewPlugin, MapViewSystems};
use tmz_terrain::{Season, baked::bake_city};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, MapViewPlugin))
        .add_systems(Startup, load)
        .add_systems(Update, frame
            .after(MapViewSystems::LoadCity)
            .before(MapViewSystems::DriveCamera))
        .run();
}

fn load(mut city: ResMut<CityView>) {
    let json = std::fs::read_to_string("city.json").unwrap();
    let map = Map::from(serde_json::from_str::<City>(&json).unwrap());
    city.source = Some(CitySource {
        key: map.id.clone(),
        bytes: bake_city(&map).into(),   // bake in build.rs for real games
        season: Season::Summer,
    });
}

fn frame(city: Res<CityView>, mut camera: ResMut<CameraControl>) {
    if let Some(bounds) = city.bounds && camera.bounds != Some(bounds) {
        camera.bounds = Some(bounds);
        camera.focus = (bounds.min + bounds.max) * 0.5;
        camera.ground_height = city.navigation_height;
        camera.focus_height = city.navigation_height;
    }
}
```

The **[user guide](docs/guide.md)** covers the city format, baking, markers,
clicks, routes, travel, fog, lighting and performance. The
[changelog](CHANGELOG.md) lists what changed between versions, and
[references](docs/references.md) the papers the generator builds on.

## Your own look

The built-in look is a European town. Themes replace it, and the generator
stays the same: a medieval town with your own castle, a Mars colony, a city
of the future, or crystal spires from a few lines of Rust.

![The sample city in four themes](docs/images/themes.jpg)

```sh
cargo run --release -p tmz_map_view --example riverside -- --theme medieval --castle old_33
cargo run --release -p tmz_map_view --example riverside -- --theme crystal
cargo run --release -p tmz_map_view --example riverside -- --pieces
```

A theme is JSON: building styles (layout, heights, roofs, walls, windows)
and land (ground colours, fields, trees, water). Code-built styles and
landmarks for your own models cover the rest. See
[section 11 of the guide](docs/guide.md#11-themes-your-own-buildings-and-land).

Pawns can be your own too: register pictures or glTF models by name in
`MarkerArt` and use them as `MarkerPiece::Custom`
([section 6](docs/guide.md#6-place-markers-and-labels)).

## Gallery

| Night | Winter |
|---|---|
| ![Night, with lit windows](docs/images/city-night.jpg) | ![Winter](docs/images/city-winter.jpg) |

The whole sample city from above:

![The sample city from above](docs/images/overview.jpg)

The same terrain as 2D maps, one per season (`tmz_terrain` without Bevy):

![Summer, autumn, winter and spring](docs/images/terrain-seasons.jpg)

## Development

```sh
cargo test --release --workspace --lib
```

To run the real-city regression tests, set `OVERWORLD_CITY_FIXTURES` to a
HostileTakeover checkout and pass `-- --include-ignored` for `tmz_terrain`.

On Linux, Bevy needs `libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.

Publish in dependency order: `tmz_map`, then `tmz_terrain`, then
`tmz_map_view`.

To regenerate the pictures in `docs/images`:

```sh
cargo run --release -p tmz_map_view --example riverside -- --screenshot city-day.png
cargo run --release -p tmz_map_view --example riverside -- --season autumn --night --screenshot city-night.png
cargo run --release -p tmz_map_view --example riverside -- --season winter --screenshot city-winter.png
cargo run --release -p tmz_map_view --example riverside -- --overview --screenshot overview.png
cargo run --release -p tmz_terrain --example preview -- crates/tmz_map_view/examples/riverside.json .
```

## License

MIT, see [LICENSE](LICENSE). The bundled DejaVu Sans font in
`crates/tmz_map_view/assets` has its own license.
