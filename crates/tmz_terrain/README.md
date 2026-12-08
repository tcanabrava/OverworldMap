# tmz_terrain

Procedural terrain for a `tmz_map` city graph. It grows roads, city blocks,
buildings, rivers, parks, forests and farmland around your places, in five
architectural styles and four seasons. It then bakes everything into one
compact asset for `tmz_map_view`. No Bevy.

Part of [Overworld map](https://github.com/tcanabrava/OverworldMap).

![The same terrain in summer, autumn, winter and spring](https://raw.githubusercontent.com/tcanabrava/OverworldMap/main/docs/images/terrain-seasons.jpg)

```rust,ignore
use tmz_map::{City, Map};
use tmz_terrain::{Season, baked::bake_city, generate};

let map = Map::from(serde_json::from_str::<City>(&json)?);

// 2D: one RGBA pixel per 3 map units.
let terrain = generate(&map, 1);
let pixels = terrain.render(Season::Autumn);

// 3D: meshes, trees, water and street paths for tmz_map_view.
// Slow for large cities, so bake in a build script.
let bytes: Vec<u8> = bake_city(&map);
```

Preview any city file as PPM images:

```sh
cargo run --release -p tmz_terrain --example preview -- city.json out_dir/
```

Your own look: a `theme::Theme` (JSON) replaces the building styles,
ground, trees and water; an `architect::Architect` builds styles in code
(domes, crystals); landmark nodes keep ground clear for your own models.

`real::RealCity` and `baked::bake_city_with_sources` put a gameplay graph on
real elevation and building data. See the [user guide](https://github.com/tcanabrava/OverworldMap/blob/main/docs/guide.md).

License: MIT
