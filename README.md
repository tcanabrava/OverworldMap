# Overworld map

Shared 3D maps for HostileTakeover and Konqui. The host chooses destinations,
routes, travel rules and arrival behavior. Both games currently resolve these
packages from an `OverworldMap` checkout beside their own checkout.

- `tmz_map` describes and queries a graph of destinations and routes, and
  samples routes and advances journeys (`tmz_map::route`, `tmz_map::camera`).
- `tmz_terrain` generates terrain and bakes city geometry from offline input.
- `tmz_map_view` renders baked maps and provides Bevy camera, marker and travel systems.

Run release tests with `cargo test --release --workspace --lib -j 2`. To run
the real-city regression tests, set `OVERWORLD_CITY_FIXTURES` to a
HostileTakeover checkout and pass `-- --include-ignored` for `tmz_terrain`.

Licensed under MIT (see `LICENSE`). The bundled marker font has its own
license in `crates/tmz_map_view/assets`.

Publish in dependency order: `tmz_map`, then `tmz_terrain`, then
`tmz_map_view`. Each internal dependency already declares the version used
when Cargo replaces the local path on packaging.
