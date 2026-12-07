# tmz_map

A city graph for board-style and travel games: places, streets, districts,
rivers and areas, with movement queries. It also has engine-independent
route sampling, journeys and a follow camera. No Bevy and no rendering; the
only dependency is `serde`.

Part of [Overworld map](https://github.com/tcanabrava/OverworldMap). Pair it with `tmz_terrain` to generate a city
around the graph and `tmz_map_view` to show it in Bevy.

![A city generated from a tmz_map graph](https://raw.githubusercontent.com/tcanabrava/OverworldMap/main/docs/images/city-day.jpg)

```rust
use tmz_map::{City, Map};

let city: City = serde_json::from_str(r#"{
    "id": "harbor", "name": "Harbor",
    "nodes": [
        {"id": "dock",   "name": "Dock",   "type": "place", "pos": [0, 0]},
        {"id": "market", "name": "Market", "type": "place", "pos": [24, 10]}
    ],
    "edges": [["dock", "market"]]
}"#)?;
let map = Map::from(city);
assert_eq!(map.distances("dock").get("market"), Some(&1));
# Ok::<(), serde_json::Error>(())
```

```rust
use std::time::Duration;
use tmz_map::route::{Journey, Route};

let route = Route::new(vec![[0., 0., 0.], [100., 0., 0.]]).unwrap();
let mut journey = Journey::new(route, "market", Duration::from_secs(2));
assert_eq!(journey.advance(Duration::from_secs(2)), Some("market"));
```

See the [user guide](https://github.com/tcanabrava/OverworldMap/blob/main/docs/guide.md) for the city JSON format.

License: MIT
