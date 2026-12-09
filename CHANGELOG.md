# Changelog

## Unreleased

### Broken world

- `Restoration` draws the whole city as a broken world (desaturated,
  tinted, flickering blocks, dead lit windows) except inside the host's
  `RepairedArea`s. New areas grow out from their centre at
  `BrokenStyle::growth`; removed ones shrink away; `settle` skips growth
  after loading a game. A glowing seam marks the organic frontier.
- Geometry never changes: ground, water, roads, buildings, trees and lit
  windows read one 256 x 256 repair mask on the GPU. Roads, buildings, trees
  and windows now use `SurfaceMaterial` (the standard material plus the
  mask).
- The game's own meshes join in with `SurfaceMaterial` and
  `RepairMask::extension`, or, for their own shaders, `BreaksWithWorld`,
  `RestorationMaterialPlugin` and the shader function
  `tmz_map_view::renderer::restoration::break_surface`.
- The example shows it with `--broken`: each place the piece reaches is
  repaired.

## 0.2.0

A new procedural city generator. Re-bake your cities: 0.2 reads 0.1 bakes,
but only a fresh bake gets the new look, and 0.1 can't read 0.2 bakes.

### Themes

- `theme::Theme` describes what a city is built of: your own building styles
  (layout, block size, heights, weighted roofs, roof and wall colours,
  windows, podiums) and land (ground colours by kind, farmland, farmsteads,
  trees and their colours, water). Themes load from JSON
  (`Theme::from_json`) and bake with `baked::bake_themed` or `baked::bake`
  with `BakeOptions`. The built-in theme is `Theme::default()` and bakes
  exactly as before.
- `architect::Architect` builds a style's buildings in code: the generator
  gives each lot's rectangle, base and height; `Builder` takes faces in
  `Paint`s and can start from the built-in building (`Builder::standard`).
- Landmarks: a node's `landmark: { radius, height }` keeps a paved circle
  clear for the game's own model and raises the navigation plane over it.
- The example takes `--theme medieval|mars|future|crystal|FILE` and
  `--castle NODE`.

### Pieces

- Your own pawn art: register pictures (camera-facing standees, optionally
  tinted by the place's colour) or 3D models (glTF scenes) by name in
  `MarkerArt` and use them as `MarkerPiece::Custom`. They keep their size on
  screen, travel, stand as companions and take clicks like the built-in
  pieces.

### Towns

- Districts blend along a density gradient instead of ending at a hard
  line. Buildings thin out and get lower towards the edge of town, and
  neighbouring styles mix where districts meet.
- One street grid for the whole map. It turns smoothly between districts and
  lines up with the city's edges and rivers.

### Buildings

- Each building is a rectangle lined up with its street, with a roof and a
  facade from a small rule set per style: steep gables in the old town,
  hipped and flat roofs in the city, podiums, setbacks and plant rooms on
  towers.
- Walls have their own materials (plaster, brick, stone, glass), separate
  from the roof colour. Facades have floors, windows and shop fronts.
- At night the view lights real window panes.

### Countryside

- Fields follow the roads and rivers. They are small near town and large far
  out, with more pasture further away.
- Hedgerows, dirt tracks (`Cell::Track`), woods that take whole fields, and
  farmsteads with a farmhouse, a barn and a yard.
- Procedural bakes carry the field layout, and the view draws field edges,
  hedges, tracks, furrows and farmyards sharp at any zoom.

### API

- `Style` is now an index into the theme's styles (`Style::OLD_TOWN` and
  friends name the built-in ones), replacing the fixed enum.
- `Cell::Roof` has a `level` (how built-up its block is); `Cell::Track` is
  new.
- Bakes carry their colours: `BakedCity::palette` (building and road colours
  for the loaded season; fixed entries in `baked::palette`) and
  `BakedCity::colors` (water, hedges, tracks, yards, trees).
  `baked::building_palette` is gone.
- `generate_themed`, `Theme::cell_color` (the free `cell_color` uses the
  built-in theme).
- `tmz_map::MapNode::landmark` and `tmz_map::Landmark`.
- `baked::BakedCity::fields` and `baked::BakedFields` hold the field layout;
  `baked::WINDOW_PALETTE` marks window panes in building meshes.
- Baked format `HTCITY10`. `load_city` still reads `HTCITY07` to `HTCITY09`.
- `MarkerAssets::spawn` takes the `MarkerArt`. `piece_hit_rect` is
  `marker_hit_rect` for a given piece.
- `LabelObstacles::viewport` can stay empty: labels then use the whole camera
  viewport.
- Procedural bakes place every map node: `CityView::places` (and
  `BakedCity::places`) give each node's world position. `BakedPlace` has an
  `id`.

### Docs

- `docs/references.md` lists the papers behind the generator.

## 0.1.0

First release: `tmz_map`, `tmz_terrain` and `tmz_map_view`.
