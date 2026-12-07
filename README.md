# Overworld map

Shared 3D maps for HostileTakeover and Konqui. The host chooses destinations,
routes, travel rules and arrival behavior. Both games currently resolve these
packages from an `OverworldMap` checkout beside their own checkout.

- `ht_map` describes and queries a graph of destinations and routes.
- `ht_terrain` generates terrain and bakes city geometry from offline input.
- `overworld-map` samples routes and advances journeys independently of Bevy.
- `ht_map_view` renders baked maps and provides Bevy camera, marker and travel systems.

Run release tests with `cargo test --release --workspace --lib -j 2`. To run
the real-city regression tests, set `OVERWORLD_CITY_FIXTURES` to a
HostileTakeover checkout and pass `-- --include-ignored` for `ht_terrain`.

For crates.io, choose a license for the shared source and add the public
repository URL to the manifests. The bundled marker font has its own license
in `crates/ht_map_view/assets`. Publish `ht_map` and `overworld-map` first,
then `ht_terrain`, then `ht_map_view`. Each internal dependency already
declares the version used when Cargo replaces the local path on packaging.
