# tmz_map_view

A 3D city map for [Bevy](https://bevyengine.org) 0.20. It draws a city baked
by `tmz_terrain`, with a strategy-game camera, seasonal lighting, lit windows
at night, place markers, collision-free labels, fog of war, animated route
highlights and a piece that hops along the streets. Pieces can be the
built-in pawns, flags and signs, or your own pictures and glTF models.

The view never makes game decisions. Your game describes the places and
routes and reads back clicks.

Part of [Overworld map](https://github.com/tcanabrava/OverworldMap).

![Markers, labels and a walking route](https://raw.githubusercontent.com/tcanabrava/OverworldMap/main/docs/images/city-day.jpg)

| Night | Winter |
|---|---|
| ![Night](https://raw.githubusercontent.com/tcanabrava/OverworldMap/main/docs/images/city-night.jpg) | ![Winter](https://raw.githubusercontent.com/tcanabrava/OverworldMap/main/docs/images/city-winter.jpg) |

```rust,ignore
use bevy::prelude::*;
use tmz_map_view::{CitySource, CityView, MapViewPlugin};
use tmz_terrain::Season;

static CITY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/city.bin"));

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, MapViewPlugin))
        .add_systems(Startup, |mut city: ResMut<CityView>| {
            city.source = Some(CitySource { key: "city".into(), bytes: CITY.into(), season: Season::Summer });
        })
        .run();
}
```

A complete host, with markers, labels, clicks, a route and travel, is in
[`examples/riverside.rs`](https://github.com/tcanabrava/OverworldMap/blob/main/crates/tmz_map_view/examples/riverside.rs):

```sh
cargo run --release -p tmz_map_view --example riverside
```

The [user guide](https://github.com/tcanabrava/OverworldMap/blob/main/docs/guide.md) explains each step.

On Linux, Bevy needs `libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.

License: MIT. The bundled DejaVu Sans font has its own license (`assets/DejaVu-LICENSE.txt`).
